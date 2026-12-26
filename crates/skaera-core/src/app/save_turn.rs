use super::SHUTDOWN_TIMEOUT;
use std::{
    fs::{File, TryLockError},
    path::Path,
    time::{Duration, Instant},
};

/// Whose turn it is to save, among the copies of an app that share a folder.
///
/// An app's windows go before it has saved, so it can be opened again while the
/// last copy is still writing. Without this it would read what's old, and later
/// write that back.
///
/// ```no_run
/// # use skaera_core as skaera;
/// use skaera::AppContext as _;
/// # fn read_settings(_: &std::path::Path) {}
/// # let folder = std::path::Path::new("");
/// # fn application() -> skaera::Application { todo!() }
/// // First, before anything saved is read.
/// let turn = skaera::SaveTurn::wait_in(folder);
/// let settings = read_settings(folder);
/// application().with_save_turn(turn).run(|cx| {
///     // It's this copy's turn from when it quits until this is done.
///     cx.on_app_quit(|cx| cx.background_spawn(async { /* Save. */ }))
///         .detach();
/// });
/// ```
pub struct SaveTurn(Option<File>);

impl SaveTurn {
    /// Waits for a copy that's closing to finish saving in `folder`, which is
    /// made if it isn't there. The turn is held by a file there, `saving.lock`.
    ///
    /// It waits as long as a copy that quits is given, [`SHUTDOWN_TIMEOUT`],
    /// and then goes ahead. Copies that stay open aren't waited for.
    pub fn wait_in(folder: &Path) -> Self {
        let file = std::fs::create_dir_all(folder).and_then(|()| {
            File::options()
                .create(true)
                .append(true)
                .open(folder.join("saving.lock"))
        });
        let turn = Self(
            file.map_err(|error| log::warn!("Nothing to take turns saving by: {error}"))
                .ok(),
        );
        turn.take(SHUTDOWN_TIMEOUT);
        turn.give();
        turn
    }

    /// Takes the turn once nobody has it, or goes ahead after `patience`.
    pub(super) fn take(&self, patience: Duration) -> bool {
        let Some(file) = &self.0 else {
            return false;
        };
        let began = Instant::now();
        loop {
            match file.try_lock() {
                Ok(()) => return true,
                Err(TryLockError::WouldBlock) if began.elapsed() < patience => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(error) => {
                    log::warn!("Saving without a turn: {error}");
                    return false;
                }
            }
        }
    }

    /// Lets the next copy have it. The system does too, should the app crash.
    pub(super) fn give(&self) {
        if let Some(file) = &self.0
            && let Err(error) = file.unlock()
        {
            log::warn!("Couldn’t give up the turn to save: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TestAppContext;
    use std::{cell::Cell, path::PathBuf, rc::Rc};

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let name = format!("skaera-turn-{}-{name}", std::process::id());
            Self(std::env::temp_dir().join(name))
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn one_opened_again_waits_for_the_last_to_save() {
        let folder = Folder::new("again");
        let last = SaveTurn::wait_in(&folder.0);
        assert!(last.take(Duration::ZERO));
        let path = folder.0.clone();
        let next = std::thread::spawn(move || {
            let _turn = SaveTurn::wait_in(&path);
            std::fs::read_to_string(path.join("saved"))
        });
        std::thread::sleep(Duration::from_millis(100));
        assert!(!next.is_finished(), "it waits");
        std::fs::write(folder.0.join("saved"), "new").unwrap();
        last.give();
        assert_eq!(next.join().unwrap().unwrap(), "new");
    }

    #[test]
    fn copies_that_stay_open_keep_nobody_waiting() {
        let folder = Folder::new("open");
        let open = SaveTurn::wait_in(&folder.0);
        let other = SaveTurn::wait_in(&folder.0);
        assert!(other.take(Duration::ZERO));
        // And one that never finishes isn't waited for for ever.
        assert!(!open.take(Duration::from_millis(20)));
    }

    #[test]
    fn an_app_has_its_turn_while_it_saves_as_it_quits() {
        let folder = Folder::new("quits");
        let cx = TestAppContext::single();
        let turn = SaveTurn::wait_in(&folder.0);
        let other = Rc::new(SaveTurn::wait_in(&folder.0));
        let free = Rc::new(Cell::new(None));
        cx.update(|cx| {
            cx.save_turn = Some(turn);
            let (other, free) = (other.clone(), free.clone());
            cx.on_app_quit(move |_| {
                let (other, free) = (other.clone(), free.clone());
                async move { free.set(Some(other.take(Duration::ZERO))) }
            })
            .detach();
        });
        cx.quit();
        assert_eq!(free.get(), Some(false), "it’s the quitting app’s turn");
        assert!(other.take(Duration::ZERO), "and then anyone’s");
    }
}

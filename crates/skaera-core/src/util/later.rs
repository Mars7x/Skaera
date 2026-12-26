use std::{
    cell::{Cell, OnceCell},
    panic::resume_unwind,
    thread::{Builder, JoinHandle},
};

/// Something a thread of its own is making, waited for only if it's wanted
/// before it's done: for what takes milliseconds and isn't needed at once.
pub struct Later<T> {
    made: OnceCell<T>,
    making: Cell<Option<JoinHandle<T>>>,
}

impl<T: Send + 'static> Later<T> {
    /// Starts making it, on a thread called `name` (15 bytes at most show).
    pub fn new(name: &str, make: impl FnOnce() -> T + Send + 'static) -> Self {
        let making = Builder::new().name(name.into()).spawn(make);
        Self {
            made: OnceCell::new(),
            making: Cell::new(Some(making.expect("starting a thread"))),
        }
    }

    /// It, waited for if it isn't done. A panic while it was made goes on
    /// here.
    pub fn get(&self) -> &T {
        self.made.get_or_init(|| {
            let making = self.making.take().expect("made once");
            making.join().unwrap_or_else(|panic| resume_unwind(panic))
        })
    }

    /// It, to keep.
    pub fn take(self) -> T {
        self.get();
        self.made.into_inner().expect("just waited for")
    }
}

#[cfg(test)]
mod tests {
    use super::Later;

    #[test]
    fn it_is_made_once_and_waited_for() {
        let (go, wait) = std::sync::mpsc::channel();
        let later = Later::new("test", move || {
            wait.recv().unwrap();
            vec![1, 2]
        });
        go.send(()).unwrap();
        assert_eq!(later.get(), &[1, 2]);
        assert_eq!(later.get(), &[1, 2]);
        assert_eq!(later.take(), [1, 2]);
    }

    #[test]
    #[should_panic(expected = "couldn't")]
    fn a_panic_goes_on_where_it_is_wanted() {
        Later::<()>::new("test", || panic!("couldn't")).get();
    }
}

//! Reading a picture's file, which may not be what its name says.

use std::{
    fs::{File, OpenOptions},
    io,
    path::Path,
};

/// The biggest file read as a picture: the most a decoder takes
/// ([`crate::sandbox::Limits::max_input`]).
pub const MOST_READ: u64 = 256 << 20;

/// Opens the picture at `path`: an ordinary file, not a pipe or a device,
/// which could block for ever or never end.
pub fn open_picture(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt as _;
    let file = OpenOptions::new()
        .read(true)
        // A pipe nobody writes to would hold the opening up.
        .custom_flags(libc::O_NONBLOCK)
        .open(path)?;
    let about = file.metadata()?;
    if !about.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "a picture that isn't a file",
        ));
    }
    if about.len() > MOST_READ {
        return Err(too_big());
    }
    Ok(file)
}

fn too_big() -> io::Error {
    io::Error::new(
        io::ErrorKind::FileTooLarge,
        format!("a picture of more than {} MiB", MOST_READ >> 20),
    )
}

/// The whole picture at `path` (see [`open_picture`]).
pub fn read_picture(path: &Path) -> io::Result<Vec<u8>> {
    use io::Read as _;
    let file = open_picture(path)?;
    let mut bytes = Vec::with_capacity(file.metadata()?.len() as usize);
    // It may have grown since.
    file.take(MOST_READ + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MOST_READ {
        return Err(too_big());
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A device or a pipe isn't read as a picture: neither ends.
    #[test]
    fn only_a_file_is_read_as_a_picture() {
        let folder = std::env::temp_dir().join(format!("skaera-read-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (file, link, pipe) = (folder.join("a"), folder.join("b"), folder.join("c"));
        std::fs::write(&file, b"picture").unwrap();
        std::os::unix::fs::symlink("/dev/zero", &link).unwrap();
        let name = std::ffi::CString::new(pipe.to_str().unwrap()).unwrap();
        // SAFETY: the name is a C string that lives through the call.
        assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
        assert_eq!(read_picture(&file).unwrap(), b"picture");
        assert!(read_picture(&link).is_err());
        assert!(read_picture(&pipe).is_err());
        assert!(read_picture(&folder).is_err());
        let huge = std::fs::File::create(folder.join("d")).unwrap();
        huge.set_len(MOST_READ + 1).unwrap();
        assert!(read_picture(&folder.join("d")).is_err());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}

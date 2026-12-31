//! The experimental library enumerates only direct children of its own directory.
#![deny(clippy::undocumented_unsafe_blocks)]

use super::*;
use std::os::fd::IntoRawFd;

const SUPPORT_NAME: &CStr = c"CommonSafe Synthetic Vault Library";
#[cfg(target_os = "macos")]
const TEST_PREFIX: &str = "/private/tmp/commonsafe-library-test.";
pub(super) const LABEL: &CStr = c"display-name";
const DIRECTORY_FLAGS: libc::c_int =
    libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC;

pub(crate) struct CreatedLibrary {
    root: Workspace,
    #[cfg(target_os = "macos")]
    test_id: Option<Uuid>,
}

pub(crate) fn valid_label(label: &str) -> bool {
    !label.is_empty()
        && label.len() <= 64
        && label.trim() == label
        && !label.chars().any(char::is_control)
}

fn open_directory_at(parent: &File, name: &CStr) -> io::Result<File> {
    // SAFETY: The borrowed File owns a live directory descriptor, name is a live NUL-terminated
    // CStr, and DIRECTORY_FLAGS do not include O_CREAT, so no mode argument is needed.
    let fd = unsafe { libc::openat(parent.as_raw_fd(), name.as_ptr(), DIRECTORY_FLAGS) };
    check(fd)?;
    // SAFETY: check(fd) accepted the successful openat descriptor. No other owner has been created;
    // File takes ownership and closes it exactly once.
    Ok(unsafe { File::from_raw_fd(fd) })
}

fn owned_directory(file: &File) -> io::Result<()> {
    let meta = file.metadata()?;
    // SAFETY: geteuid takes no pointer arguments and returns the current effective user ID.
    if meta.uid() != unsafe { libc::geteuid() } || meta.mode() & 0o022 != 0 {
        return Err(invalid());
    }
    Ok(())
}

#[cfg(target_os = "macos")]
#[deny(clippy::multiple_unsafe_ops_per_block)]
fn account_home() -> io::Result<PathBuf> {
    let mut account = std::mem::MaybeUninit::<libc::passwd>::uninit();
    let mut result = std::ptr::null_mut();
    let mut buffer = vec![0; 16 * 1024];
    // SAFETY: geteuid has no pointer arguments or caller preconditions.
    let uid = unsafe { libc::geteuid() };
    // SAFETY: account and result are writable output storage, and the initialized vector supplies
    // its entire length as writable scratch space. They remain live and separate for the
    // synchronous libc call.
    let status = unsafe {
        libc::getpwuid_r(
            uid,
            account.as_mut_ptr(),
            buffer.as_mut_ptr(),
            buffer.len(),
            &mut result,
        )
    };
    if status != 0 {
        return Err(io::Error::from_raw_os_error(status));
    }
    if result.is_null() {
        return Err(invalid());
    }
    // SAFETY: A zero return and non-null result mean getpwuid_r initialized the supplied passwd
    // record. Its string pointers refer to the still-live scratch buffer.
    let home = unsafe { account.assume_init().pw_dir };
    if home.is_null() {
        return Err(invalid());
    }
    let path = PathBuf::from(OsStr::from_bytes(
        // SAFETY: On successful getpwuid_r, the non-null pw_dir points to a NUL-terminated string
        // in buffer. The PathBuf copies the bytes before that buffer is dropped.
        unsafe { CStr::from_ptr(home) }.to_bytes(),
    ));
    if !path.is_absolute() {
        return Err(invalid());
    }
    Ok(path)
}

impl CreatedLibrary {
    #[cfg(target_os = "macos")]
    pub(crate) fn application_support() -> io::Result<Self> {
        Self::application_support_at(account_home()?, None)
    }

    #[cfg(target_os = "macos")]
    fn application_support_at(path: PathBuf, test_id: Option<Uuid>) -> io::Result<Self> {
        let home = OpenOptions::new()
            .read(true)
            .custom_flags(DIRECTORY_FLAGS)
            .open(&path)?;
        owned_directory(&home)?;
        if test_id.is_some() && !private(&home.metadata()?, 0o700) {
            return Err(invalid());
        }
        let library = open_directory_at(&home, c"Library")?;
        owned_directory(&library)?;
        let support = open_directory_at(&library, c"Application Support")?;
        owned_directory(&support)?;
        let mut result = Self::open_in_support(&path.join("Library/Application Support"), support)?;
        result.test_id = test_id;
        Ok(result)
    }

    #[cfg(target_os = "ios")]
    pub(crate) fn mobile_application_support(path: &Path) -> io::Result<Self> {
        if !path.is_absolute() || !path.ends_with("Library/Application Support") {
            return Err(invalid());
        }
        let support = OpenOptions::new()
            .read(true)
            .custom_flags(DIRECTORY_FLAGS)
            .open(path)?;
        owned_directory(&support)?;
        Self::open_in_support(path, support)
    }

    fn open_in_support(path: &Path, support: File) -> io::Result<Self> {
        // SAFETY: support owns a live descriptor, the static CStr is NUL-terminated, and mkdirat
        // only borrows them during the call.
        if unsafe { libc::mkdirat(support.as_raw_fd(), SUPPORT_NAME.as_ptr(), 0o700) } < 0 {
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::AlreadyExists {
                return Err(error);
            }
        } else {
            support.sync_all()?;
        }
        let dir = open_directory_at(&support, SUPPORT_NAME)?;
        if !private(&dir.metadata()?, 0o700) {
            return Err(invalid());
        }
        Ok(Self {
            root: Workspace {
                path: path.join(OsStr::from_bytes(SUPPORT_NAME.to_bytes())),
                dir,
            },
            #[cfg(target_os = "macos")]
            test_id: None,
        })
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn new_test() -> io::Result<Self> {
        let id = Uuid::new_v4();
        let path = PathBuf::from(format!("{TEST_PREFIX}{id}"));
        let mut builder = std::fs::DirBuilder::new();
        builder.mode(0o700);
        builder.create(&path)?;
        builder.create(path.join("Library"))?;
        builder.create(path.join("Library/Application Support"))?;
        Self::open_test(id)
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn open_test(id: Uuid) -> io::Result<Self> {
        if id.get_version() != Some(uuid::Version::Random) {
            return Err(invalid());
        }
        let path = PathBuf::from(format!("{TEST_PREFIX}{id}"));
        Self::application_support_at(path, Some(id))
    }

    fn verify_root(&self) -> io::Result<()> {
        let actual = OpenOptions::new()
            .read(true)
            .custom_flags(DIRECTORY_FLAGS)
            .open(&self.root.path)?
            .metadata()?;
        let held = self.root.dir.metadata()?;
        if !private(&actual, 0o700) || (actual.dev(), actual.ino()) != (held.dev(), held.ino()) {
            return Err(invalid());
        }
        Ok(())
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn test_id(&self) -> Option<Uuid> {
        self.test_id
    }

    pub(super) fn identity(&self) -> io::Result<(u64, u64)> {
        let metadata = self.root.dir.metadata()?;
        Ok((metadata.dev(), metadata.ino()))
    }

    pub(super) fn sync(&self) -> io::Result<()> {
        self.root.dir.sync_all()
    }

    pub(super) fn create_workspace(&self) -> io::Result<Uuid> {
        self.verify_root()?;
        let id = Uuid::new_v4();
        let name = CString::new(id.to_string()).map_err(io::Error::other)?;
        // SAFETY: The library holds its root directory descriptor; the UUID CString lives for this
        // call and supplies a NUL-terminated single component.
        check(unsafe { libc::mkdirat(self.root.dir.as_raw_fd(), name.as_ptr(), 0o700) })?;
        Ok(id)
    }

    pub(super) fn open_workspace(&self, id: Uuid) -> io::Result<Workspace> {
        self.verify_root()?;
        if id.get_version() != Some(uuid::Version::Random) {
            return Err(invalid());
        }
        let name = CString::new(id.to_string()).map_err(io::Error::other)?;
        let dir = open_directory_at(&self.root.dir, &name)?;
        if !private(&dir.metadata()?, 0o700) {
            return Err(invalid());
        }
        Ok(Workspace {
            path: self.root.path.join(OsStr::from_bytes(name.to_bytes())),
            dir,
        })
    }

    pub(crate) fn rows(self: &Arc<Self>) -> io::Result<Vec<(Uuid, String)>> {
        self.verify_root()?;
        let mut rows = Vec::new();
        for id in self.workspace_ids()? {
            let Ok(store) = CreatedStore::in_library(self.clone(), id) else {
                continue;
            };
            if store.load().is_ok() {
                if let Ok(label) = store.label() {
                    rows.push((id, label));
                }
            }
        }
        rows.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
        Ok(rows)
    }

    #[deny(clippy::multiple_unsafe_ops_per_block)]
    fn workspace_ids(&self) -> io::Result<Vec<Uuid>> {
        // A fresh descriptor is used so enumeration never follows a substituted
        // path and does not change the held descriptor's directory cursor.
        let dir = open_directory_at(&self.root.dir, c".")?;
        let fd = dir.into_raw_fd();
        // SAFETY: dir.into_raw_fd transfers sole ownership of the open directory descriptor to this
        // function. fdopendir consumes it if successful.
        let stream = unsafe { libc::fdopendir(fd) };
        if stream.is_null() {
            let error = io::Error::last_os_error();
            // SAFETY: fdopendir failed and therefore did not take ownership of fd; no File remains
            // and this is the sole close.
            unsafe { libc::close(fd) };
            return Err(error);
        }
        struct Listing(*mut libc::DIR);
        impl Drop for Listing {
            fn drop(&mut self) {
                // SAFETY: Listing is constructed only after successful fdopendir and exclusively
                // owns that DIR stream. Drop runs once and closedir also closes its descriptor.
                unsafe { libc::closedir(self.0) };
            }
        }
        let listing = Listing(stream);
        let mut ids = Vec::new();
        for _ in 0..1024 {
            // SAFETY: On Apple libc, __error returns this thread's writable errno pointer.
            let errno = unsafe { libc::__error() };
            // SAFETY: The pointer is valid for this thread and the write precedes readdir.
            unsafe { *errno = 0 };
            // SAFETY: Listing exclusively owns the open DIR stream; the call is synchronous.
            let entry = unsafe { libc::readdir(listing.0) };
            if entry.is_null() {
                let error = io::Error::last_os_error();
                return if error.raw_os_error() == Some(0) {
                    Ok(ids)
                } else {
                    Err(error)
                };
            }
            // SAFETY: A non-null readdir result points to a valid dirent until the next
            // readdir or closedir on this stream.
            let name_bytes = unsafe { &(*entry).d_name };
            // SAFETY: readdir guarantees d_name is NUL-terminated within the dirent.
            let name = unsafe { CStr::from_ptr(name_bytes.as_ptr()) };
            if let Ok(name) = name.to_str() {
                if let Ok(id) = Uuid::parse_str(name) {
                    if id.to_string() == name {
                        ids.push(id);
                    }
                }
            }
        }
        Err(io::Error::other(
            "prototype vault library enumeration limit exceeded",
        ))
    }
}

#[cfg(all(target_os = "macos", feature = "synthetic-editor"))]
impl CreatedLibrary {
    pub(super) fn restore_workspace(&self, id: Uuid, create: bool) -> io::Result<Workspace> {
        self.verify_root()?;
        if self.test_id().is_none() || id.get_version() != Some(uuid::Version::Random) {
            return Err(invalid());
        }
        // The noncatalog name and lack of an authored manifest prevent this
        // copy from entering the existing writable library.
        let name = CString::new(format!("restore-{id}")).map_err(|error| {
            crate::redacted_io_error::invalid_encoding_data(
                "created-vault workspace or commit did not verify",
                error.into(),
            )
        })?;
        if create {
            // SAFETY: The library retains its rooted directory descriptor; the restore-id CString
            // is live and NUL-terminated, and mkdirat does not retain it.
            check(unsafe { libc::mkdirat(self.root.dir.as_raw_fd(), name.as_ptr(), 0o700) })?;
        }
        let dir = open_directory_at(&self.root.dir, &name)?;
        if !private(&dir.metadata()?, 0o700) {
            return Err(invalid());
        }
        Ok(Workspace {
            path: self.root.path.join(OsStr::from_bytes(name.to_bytes())),
            dir,
        })
    }
}

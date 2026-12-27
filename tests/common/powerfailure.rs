use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use boltdb::{DB, OpenFileHook, Options, open_flags};

pub const PAGE_SIZE: usize = 4096;

#[allow(clippy::enum_variant_names)]
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Schedule {
    DropWrites { after_writes: usize },
    ShortWrites { after_writes: usize, bytes: usize },
    ErrorWrites,
}

pub fn drop_writes(after_writes: usize) -> Schedule {
    Schedule::DropWrites { after_writes }
}

pub fn short_writes(after_writes: usize, bytes: usize) -> Schedule {
    Schedule::ShortWrites {
        after_writes,
        bytes,
    }
}

pub fn error_writes() -> Schedule {
    Schedule::ErrorWrites
}

pub struct FaultyFile {
    path: PathBuf,
    schedule: Schedule,
    opens: Arc<Mutex<Vec<(i32, u32)>>>,
}

impl FaultyFile {
    pub fn new(path: impl AsRef<Path>, schedule: Schedule) -> Self {
        Self {
            path: path.as_ref().to_path_buf(),
            schedule,
            opens: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn schedule(&self) -> Schedule {
        self.schedule
    }

    pub fn opens(&self) -> Vec<(i32, u32)> {
        self.opens.lock().unwrap().clone()
    }

    pub fn hook(&self) -> OpenFileHook {
        let opens = self.opens.clone();
        Arc::new(move |path: &Path, flags: i32, mode: u32| {
            opens.lock().unwrap().push((flags, mode));
            let mut options = std::fs::OpenOptions::new();
            options.read(true);
            if flags & open_flags::O_RDWR != 0 {
                options.write(true);
            }
            if flags & open_flags::O_CREAT != 0 {
                options.create(true);
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(mode);
            }
            options.open(path)
        })
    }
}

pub fn with_faulty_file<F>(path: impl AsRef<Path>, schedule: Schedule, f: F) -> boltdb::Result<()>
where
    F: FnOnce(&DB) -> boltdb::Result<()>,
{
    let faulty = FaultyFile::new(path.as_ref(), schedule);
    let options = Options::default()
        .page_size(PAGE_SIZE)
        .open_file(faulty.hook());
    #[cfg(debug_assertions)]
    let options = options.test_write_fault(match faulty.schedule() {
        Schedule::DropWrites { after_writes } => boltdb::PowerFailSchedule::Drop {
            after: after_writes,
        },
        Schedule::ShortWrites {
            after_writes,
            bytes,
        } => boltdb::PowerFailSchedule::Short {
            after: after_writes,
            bytes,
        },
        Schedule::ErrorWrites => boltdb::PowerFailSchedule::Error { after: 0 },
    });
    let db = DB::open_with(path, options)?;
    let result = f(&db);
    let close_result = db.close();
    result.and(close_result)
}

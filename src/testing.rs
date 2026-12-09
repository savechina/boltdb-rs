use std::ops::{Deref, DerefMut};

use tempfile::{Builder, NamedTempFile};

use crate::{DB, db::Options};

pub(crate) fn temp_file() -> crate::Result<NamedTempFile> {
    let temp_file = Builder::new().prefix("boltdb-").suffix(".db").tempfile()?;

    Ok(temp_file)
}

pub(crate) struct TestDb {
    /// RAII guard: keeps the temp file alive for the test duration.
    _temp_file: NamedTempFile,
    pub(crate) db: Option<DB>,
}

impl Deref for TestDb {
    type Target = DB;

    fn deref(&self) -> &Self::Target {
        self.db.as_ref().unwrap()
    }
}

impl DerefMut for TestDb {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.db.as_mut().unwrap()
    }
}

impl TestDb {
    pub(crate) fn new() -> crate::Result<Self> {
        Self::with_options(Options::default())
    }
    pub(crate) fn with_options(options: Options) -> crate::Result<Self> {
        let temp_file = temp_file()?;

        let db = DB::open_with(temp_file.path(), options.clone())?;

        Ok(Self {
            _temp_file: temp_file,
            db: Some(db),
        })
    }
}

//! The one owner of `Config`. It is persisted as a single JSON file. Everyone else reads a
//! snapshot or changes it through `update`, which saves and announces the change.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use rso_core::Config;

const FILE_NAME: &str = "config.json";

/// What went wrong with the config file, for the UI to show. Neither stops the app.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigHealth {
    /// The file on disk could not be used, so it was renamed to this file and defaults were loaded.
    pub set_aside: Option<String>,
    /// The last attempt to save failed. The change is still in effect until the app closes.
    pub save_error: Option<String>,
}

struct Inner {
    config: Config,
    /// Counts accepted changes, so a reader can tell cheaply whether its copy is stale.
    revision: u64,
    health: ConfigHealth,
}

pub struct ConfigStore {
    path: PathBuf,
    inner: Mutex<Inner>,
    on_change: Box<dyn Fn(&Config) + Send + Sync>,
}

impl ConfigStore {
    /// Loads `config.json` from `dir`. A missing file means defaults. A file that cannot be
    /// used is kept aside under another name and defaults are loaded, never a crash.
    pub fn open(dir: &Path, on_change: impl Fn(&Config) + Send + Sync + 'static) -> ConfigStore {
        let path = dir.join(FILE_NAME);
        let (config, set_aside) = load(&path);
        ConfigStore {
            path,
            inner: Mutex::new(Inner {
                config,
                revision: 0,
                health: ConfigHealth {
                    set_aside,
                    save_error: None,
                },
            }),
            on_change: Box::new(on_change),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        // `Inner` is only ever replaced whole, so a poisoned lock still holds coherent data.
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn snapshot(&self) -> Config {
        self.lock().config.clone()
    }

    pub fn revision(&self) -> u64 {
        self.lock().revision
    }

    pub fn health(&self) -> ConfigHealth {
        self.lock().health.clone()
    }

    /// Applies `change`. If it altered the config, the file is rewritten and `on_change` runs
    /// with the new value. A change that alters nothing saves and announces nothing.
    pub fn update<R>(&self, change: impl FnOnce(&mut Config) -> R) -> R {
        let (result, announced) = {
            let mut inner = self.lock();
            let before = inner.config.clone();
            let result = change(&mut inner.config);
            if inner.config == before {
                (result, None)
            } else {
                inner.revision += 1;
                inner.health.save_error = save(&self.path, &inner.config).err();
                (result, Some(inner.config.clone()))
            }
        };
        if let Some(config) = announced {
            (self.on_change)(&config);
        }
        result
    }
}

/// The config and, when the file had to be set aside, the name it was moved to.
fn load(path: &Path) -> (Config, Option<String>) {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return (Config::default(), None),
        Err(_) => return (Config::default(), set_aside(path)),
    };
    match Config::from_json(&text) {
        Ok(config) => (config, None),
        Err(_) => (Config::default(), set_aside(path)),
    }
}

/// Renames the unusable file so the next save does not overwrite it. `None` if even that failed.
fn set_aside(path: &Path) -> Option<String> {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let name = path.file_name()?.to_string_lossy().into_owned();
    (0..100).find_map(|attempt| {
        let suffix = if attempt == 0 {
            String::new()
        } else {
            format!("-{attempt}")
        };
        let target = path.with_file_name(format!("{name}.bad-{stamp}{suffix}"));
        if target.exists() {
            return None;
        }
        fs::rename(path, &target).ok()?;
        target.file_name().map(|n| n.to_string_lossy().into_owned())
    })
}

/// Writes next to the file and renames over it, so a crash mid-write leaves the old file whole.
fn save(path: &Path, config: &Config) -> Result<(), String> {
    let write = || -> io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let temp = path.with_extension("json.tmp");
        fs::write(&temp, config.to_json())?;
        fs::rename(&temp, path)
    };
    write().map_err(|e| format!("could not save {}: {e}", path.display()))
}

#[cfg(test)]
pub(crate) mod test_support {
    use std::fs;
    use std::ops::Deref;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A path under the temp folder that is removed, file or folder, when it goes out of scope.
    pub struct Scratch(PathBuf);

    impl Scratch {
        pub fn new(label: &str) -> Scratch {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "rso-test-{}-{label}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            let _ = fs::remove_dir_all(&path);
            Scratch(path)
        }
    }

    impl Deref for Scratch {
        type Target = Path;
        fn deref(&self) -> &Path {
            &self.0
        }
    }

    impl AsRef<Path> for Scratch {
        fn as_ref(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
            let _ = fs::remove_file(&self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rso_core::{Assignment, Axis, AxisRef, DeviceId, Pedal, PedalBinding};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    use super::test_support::Scratch;

    fn scratch_dir(label: &str) -> Scratch {
        Scratch::new(label)
    }

    fn throttle() -> Assignment {
        Assignment::Pedal(
            Pedal::Throttle,
            PedalBinding {
                source: AxisRef {
                    device: DeviceId::new("DEV".into()),
                    axis: Axis::Y,
                },
                released: 65535,
                pressed: 0,
            },
        )
    }

    fn quiet(dir: &Path) -> ConfigStore {
        ConfigStore::open(dir, |_| {})
    }

    #[test]
    fn a_missing_file_means_defaults_and_nothing_is_written_yet() {
        let dir = scratch_dir("missing");
        let store = quiet(&dir);
        assert_eq!(store.snapshot(), Config::default());
        assert_eq!(store.health(), ConfigHealth::default());
        assert!(!dir.join("config.json").exists());
    }

    #[test]
    fn a_change_is_saved_and_a_new_store_reads_it_back() {
        let dir = scratch_dir("roundtrip");
        let store = quiet(&dir);
        store.update(|c| c.bindings.assign(throttle()));
        store.update(|c| c.bindings.steering_range_deg = 540);

        let reopened = quiet(&dir);
        assert_eq!(reopened.snapshot(), store.snapshot());
        assert!(reopened.snapshot().bindings.throttle.is_some());
        assert_eq!(reopened.snapshot().bindings.steering_range_deg, 540);
        assert!(!dir.join("config.json.tmp").exists());
    }

    #[test]
    fn each_real_change_bumps_the_revision_and_announces_the_new_config() {
        let dir = scratch_dir("announce");
        let seen = Arc::new(Mutex::new(Vec::<Config>::new()));
        let sink = Arc::clone(&seen);
        let store = ConfigStore::open(&dir, move |c| sink.lock().unwrap().push(c.clone()));

        assert_eq!(store.revision(), 0);
        store.update(|c| c.bindings.assign(throttle()));
        assert_eq!(store.revision(), 1);
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert!(seen[0].bindings.throttle.is_some());
    }

    #[test]
    fn a_change_that_alters_nothing_saves_and_announces_nothing() {
        let dir = scratch_dir("noop");
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&calls);
        let store = ConfigStore::open(&dir, move |_| {
            counter.fetch_add(1, Ordering::Relaxed);
        });
        store.update(|c| c.bindings.steering_range_deg = 900);
        assert_eq!(store.revision(), 0);
        assert_eq!(calls.load(Ordering::Relaxed), 0);
        assert!(!dir.join("config.json").exists());
    }

    #[test]
    fn update_returns_what_the_change_returned() {
        let dir = scratch_dir("result");
        let store = quiet(&dir);
        store.update(|c| c.bindings.assign(throttle()));
        let cleared = store.update(|c| {
            c.bindings.assign(Assignment::Pedal(
                Pedal::Brake,
                PedalBinding {
                    source: AxisRef {
                        device: DeviceId::new("DEV".into()),
                        axis: Axis::Y,
                    },
                    released: 65535,
                    pressed: 0,
                },
            ))
        });
        assert_eq!(cleared, vec![rso_core::Control::Throttle]);
    }

    #[test]
    fn a_corrupt_file_is_kept_aside_and_defaults_load() {
        let dir = scratch_dir("corrupt");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("config.json"), "{ this is not json").unwrap();

        let store = quiet(&dir);
        assert_eq!(store.snapshot(), Config::default());
        let aside = store
            .health()
            .set_aside
            .expect("the bad file was set aside");
        assert!(aside.starts_with("config.json.bad-"), "{aside}");
        assert_eq!(
            fs::read_to_string(dir.join(&aside)).unwrap(),
            "{ this is not json"
        );
        assert!(!dir.join("config.json").exists());
    }

    #[test]
    fn saving_after_a_bad_file_does_not_overwrite_the_kept_copy() {
        let dir = scratch_dir("keep");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("config.json"), "garbage").unwrap();
        let store = quiet(&dir);
        let aside = store.health().set_aside.unwrap();
        store.update(|c| c.bindings.assign(throttle()));
        assert_eq!(fs::read_to_string(dir.join(aside)).unwrap(), "garbage");
        assert!(Config::from_json(&fs::read_to_string(dir.join("config.json")).unwrap()).is_ok());
    }

    #[test]
    fn a_file_from_another_version_is_kept_aside_not_guessed_at() {
        let dir = scratch_dir("version");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("config.json"), r#"{"version":99}"#).unwrap();
        let store = quiet(&dir);
        assert_eq!(store.snapshot(), Config::default());
        assert!(store.health().set_aside.is_some());
    }

    #[test]
    fn a_file_that_is_not_text_does_not_crash_the_load() {
        let dir = scratch_dir("binary");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("config.json"), [0xff, 0xfe, 0x00, 0x9f]).unwrap();
        let store = quiet(&dir);
        assert_eq!(store.snapshot(), Config::default());
        assert!(store.health().set_aside.is_some());
    }

    #[test]
    fn two_bad_files_in_the_same_second_are_both_kept() {
        let dir = scratch_dir("twice");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("config.json"), "one").unwrap();
        let first = quiet(&dir).health().set_aside.unwrap();
        fs::write(dir.join("config.json"), "two").unwrap();
        let second = quiet(&dir).health().set_aside.unwrap();
        assert_ne!(first, second);
        assert_eq!(fs::read_to_string(dir.join(first)).unwrap(), "one");
        assert_eq!(fs::read_to_string(dir.join(second)).unwrap(), "two");
    }

    #[test]
    fn a_failed_save_is_reported_and_the_change_stays_in_effect() {
        let dir = scratch_dir("unwritable");
        // The directory path is a file, so the directory cannot be created.
        fs::write(&dir, "in the way").unwrap();
        let store = quiet(&dir);
        store.update(|c| c.bindings.assign(throttle()));
        assert!(store.snapshot().bindings.throttle.is_some());
        assert!(store.health().save_error.is_some());
        let _ = fs::remove_file(&dir);
    }

    #[test]
    fn a_later_good_save_clears_the_save_error() {
        let dir = scratch_dir("recover");
        fs::write(&dir, "in the way").unwrap();
        let store = quiet(&dir);
        store.update(|c| c.bindings.assign(throttle()));
        assert!(store.health().save_error.is_some());
        fs::remove_file(&dir).unwrap();
        store.update(|c| c.bindings.steering_range_deg = 720);
        assert_eq!(store.health().save_error, None);
        assert!(dir.join("config.json").exists());
    }
}

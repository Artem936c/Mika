use super::{Error, Json, Result};
use libloading::Library;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::ffi::{c_char, c_void, CStr, CString};
use std::fs::File;
use std::path::Path;
use std::ptr::NonNull;

#[cfg(windows)]
const FILES: &[(&str, &str)] = &[
    (
        "tdjson.dll",
        "7cb20236cf37288d3aac7215dc38d8008bb131663b6e52883a18bc706dacf976",
    ),
    (
        "libcrypto-3-x64.dll",
        "16475399aad4f600ddc657d56ae983aee4a3e68f23b0dce888e26f9be6000906",
    ),
    (
        "libssl-3-x64.dll",
        "d1c203946aa46bc1882f392b9ed07e5fe600f93a69d302af2fa1acaaaa9442bf",
    ),
    (
        "libz.dll",
        "e72b45a2f6ad63bb806313658eb8a31a24cb47018557787f80930b09cf1335cf",
    ),
];
#[cfg(not(windows))]
const FILES: &[(&str, &str)] = &[(
    "libtdjson.so",
    "60aa104ed84f507dc7de2349d53edd9b7f85d6049de10e5d22511c5e193f22d1",
)];

fn regular(path: &Path, directory: bool) -> Result<()> {
    let metadata = path.symlink_metadata().map_err(|_| Error::Library)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return Err(Error::Library);
        }
    }
    if metadata.is_symlink()
        || (if directory {
            !metadata.is_dir()
        } else {
            !metadata.is_file() || metadata.len() > 96 * 1024 * 1024
        })
    {
        return Err(Error::Library);
    }
    Ok(())
}

fn pinned(directory: &Path, files: &[(&str, &str)]) -> Result<Vec<File>> {
    if !directory.is_absolute() {
        return Err(Error::Library);
    }
    regular(directory, true)?;
    // The Windows loader also resolves transitive dependencies in this
    // directory. A local DLL with a system runtime's name must not shadow it.
    let entries = std::fs::read_dir(directory).map_err(|_| Error::Library)?;
    for entry in entries {
        let path = entry.map_err(|_| Error::Library)?.path();
        if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("dll"))
            && !files.iter().any(|(file, _)| {
                path.file_name()
                    .is_some_and(|s| s.eq_ignore_ascii_case(file))
            })
        {
            return Err(Error::Library);
        }
    }
    let mut handles = Vec::with_capacity(files.len());
    for &(file, wanted) in files {
        let path = directory.join(file);
        regular(&path, false)?;
        let mut options = File::options();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // Keep each dependency open with FILE_SHARE_READ only until LoadLibraryEx returns.
            options.share_mode(1);
        }
        let mut source = options.open(&path).map_err(|_| Error::Library)?;
        let mut hash = Sha256::new();
        std::io::copy(&mut source, &mut hash).map_err(|_| Error::Library)?;
        if format!("{:x}", hash.finalize()) != wanted {
            return Err(Error::Library);
        }
        handles.push(source);
    }
    Ok(handles)
}

#[cfg(test)]
fn verify(directory: &Path, files: &[(&str, &str)]) -> Result<()> {
    pinned(directory, files).map(drop)
}

type Create = unsafe extern "C" fn() -> *mut c_void;
type SendJson = unsafe extern "C" fn(*mut c_void, *const c_char);
type Receive = unsafe extern "C" fn(*mut c_void, f64) -> *const c_char;
type Execute = unsafe extern "C" fn(*mut c_void, *const c_char) -> *const c_char;
type Destroy = unsafe extern "C" fn(*mut c_void);

pub(super) struct Api {
    _library: Library,
    create: Create,
    send: SendJson,
    receive: Receive,
    execute: Execute,
    destroy: Destroy,
}
fn encoded(value: &Value) -> Result<CString> {
    CString::new(value.to_string()).map_err(|_| Error::Protocol)
}
// SAFETY: only for TDLib's borrowed, null-terminated JSON. Copy before the
// next call to receive/execute on this thread, never return a borrowed view.
unsafe fn decode(message: *const c_char) -> Result<Value> {
    if message.is_null() {
        return Err(Error::Protocol);
    }
    let raw = unsafe { CStr::from_ptr(message) }.to_bytes();
    if raw.len() > 16 * 1024 * 1024 {
        return Err(Error::Protocol);
    }
    serde_json::from_slice(raw).map_err(|_| Error::Protocol)
}

impl Api {
    pub(super) fn load(directory: &Path) -> Result<Self> {
        let _handles = pinned(directory, FILES)?;
        let path = directory.join(FILES[0].0);
        // SAFETY: fixed ABI and symbols from the pinned x64 package.
        // Library lifetime exceeds all clients and exported functions.
        unsafe {
            #[cfg(windows)]
            let library: Library = {
                use libloading::os::windows::{
                    Library as WinLibrary, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
                    LOAD_LIBRARY_SEARCH_SYSTEM32,
                };
                WinLibrary::load_with_flags(
                    path,
                    LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
                )
                .map_err(|_| Error::Library)?
                .into()
            };
            #[cfg(not(windows))]
            let library = Library::new(path).map_err(|_| Error::Library)?;
            let api = Self {
                create: *library
                    .get::<Create>(b"td_json_client_create\0")
                    .map_err(|_| Error::Library)?,
                send: *library
                    .get::<SendJson>(b"td_json_client_send\0")
                    .map_err(|_| Error::Library)?,
                receive: *library
                    .get::<Receive>(b"td_json_client_receive\0")
                    .map_err(|_| Error::Library)?,
                execute: *library
                    .get::<Execute>(b"td_json_client_execute\0")
                    .map_err(|_| Error::Library)?,
                destroy: *library
                    .get::<Destroy>(b"td_json_client_destroy\0")
                    .map_err(|_| Error::Library)?,
                _library: library,
            };
            for value in [
                json!({"@type":"setLogVerbosityLevel","new_verbosity_level":0}),
                json!({"@type":"setLogStream","log_stream":{"@type":"logStreamEmpty"}}),
            ] {
                if api.execute(&value)?["@type"] != "ok" {
                    return Err(Error::Library);
                }
            }
            Ok(api)
        }
    }

    fn execute(&self, value: &Value) -> Result<Value> {
        let req = encoded(value)?;
        // SAFETY: TDLib accepts a null client for stateless synchronous requests.
        unsafe { decode((self.execute)(std::ptr::null_mut(), req.as_ptr())) }
    }
}

/// Owned only by one worker. No cross-thread raw pointers or simultaneous receives.
pub(super) struct Client<'a> {
    api: &'a Api,
    handle: NonNull<c_void>,
}
impl<'a> Client<'a> {
    pub(super) fn new(api: &'a Api) -> Result<Self> {
        // SAFETY: the pinned function creates this client's only handle.
        let handle = NonNull::new(unsafe { (api.create)() }).ok_or(Error::Library)?;
        Ok(Self { api, handle })
    }
}
impl Json for Client<'_> {
    fn send(&mut self, value: &Value) -> Result<()> {
        let req = encoded(value)?;
        // SAFETY: TDLib copies the C string during this call.
        unsafe {
            (self.api.send)(self.handle.as_ptr(), req.as_ptr());
        }
        Ok(())
    }
    fn receive(&mut self, seconds: f64) -> Result<Option<Value>> {
        // SAFETY: only this worker calls receive, consuming the result immediately.
        let raw = unsafe { (self.api.receive)(self.handle.as_ptr(), seconds) };
        if raw.is_null() {
            return Ok(None);
        }
        unsafe { decode(raw) }.map(Some)
    }
}
impl Drop for Client<'_> {
    fn drop(&mut self) {
        // SAFETY: unique live handle with no outstanding receive on this thread.
        unsafe {
            (self.api.destroy)(self.handle.as_ptr());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn never_loads_a_different_or_linked_library() {
        let d = tempfile::tempdir().unwrap();
        let lib = d.path().join("tdjson.dll");
        std::fs::write(&lib, b"not a dll").unwrap();
        assert_eq!(
            verify(d.path(), &[("tdjson.dll", &"0".repeat(64))]),
            Err(Error::Library)
        );
        assert_eq!(
            verify(d.path(), &[("missing.dll", &"0".repeat(64))]),
            Err(Error::Library)
        );
        #[cfg(unix)]
        {
            use sha2::{Digest, Sha256};
            let linked = d.path().join("dep");
            std::os::unix::fs::symlink(&lib, &linked).unwrap();
            let digest = format!("{:x}", Sha256::digest(b"not a dll"));
            assert_eq!(verify(d.path(), &[("tdjson.dll", &digest)]), Ok(()));
            assert_eq!(verify(d.path(), &[("dep", &digest)]), Err(Error::Library));
            std::fs::write(d.path().join("VCRUNTIME140.dll"), b"unexpected").unwrap();
            assert_eq!(
                verify(d.path(), &[("tdjson.dll", &digest)]),
                Err(Error::Library)
            );
        }
    }

    #[test]
    #[ignore = "local pinned TDLib package, no account or connection"]
    fn local_tdlib_abi_parses_json_without_logging_in() {
        let folder = std::path::PathBuf::from(std::env::var_os("MIKA_TEST_TDLIB").unwrap());
        let api = Api::load(&folder).unwrap();
        let v=api.execute(&json!({"@type":"getJsonString","json_value":{"@type":"jsonValueString","value":"Мика"}})).unwrap();
        assert_eq!(v["@type"], "text");
        assert_eq!(
            serde_json::from_str::<String>(v["text"].as_str().unwrap()).unwrap(),
            "Мика"
        );
        let mut pipe = Client::new(&api).unwrap();
        pipe.send(&json!({"@type":"getAuthorizationState","@extra":"ready"}))
            .unwrap();
        for _ in 0..200 {
            if let Some(next) = pipe.receive(0.02).unwrap() {
                if next["@extra"] == "ready" {
                    assert_eq!(next["@type"], "authorizationStateWaitTdlibParameters");
                    return;
                }
            }
        }
        panic!("No TDLib state");
    }
}

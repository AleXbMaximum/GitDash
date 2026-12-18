//! At-rest protection for stored credentials, delegated to whatever the platform already
//! trusts with the login session.
//!
//! GitDash keeps its own credential cache rather than reading the operating system's Git
//! helper chain, but "its own" describes *ownership*, not *exposure*: a token sitting in a
//! readable file is a token any process running as this user can take. Each platform already
//! ships the mechanism for this, so nothing here invents cryptography.
//!
//! | Platform | Mechanism |
//! |---|---|
//! | Windows | DPAPI (`CryptProtectData`), keyed to the user account — the same primitive Git Credential Manager's own `dpapi_store` uses |
//! | macOS | The login keychain, one generic-password item per scope |
//! | Other | An owner-only file, which is the honest fallback rather than a pretend one |
//!
//! Dependency direction: standard library only, per `git/`'s rule. The Windows and macOS
//! paths declare the system entry points directly — a raw `extern` block is not a crate, so
//! the zero-dependency guarantee in Cargo.toml still holds.
//!
//! The two shapes differ on purpose. DPAPI is a *transform*, so Windows encrypts the whole
//! store as one blob and the caller still owns a file. The keychain is a *store*, so macOS
//! has no file containing the secret and each scope is an item the user can inspect and revoke
//! in Keychain Access. `Vault` is the seam that hides which of the two a platform is.

use std::path::Path;

/// What a platform can do with a credential record, stated so the store above does not have
/// to know whether it is holding a file or talking to a keychain.
///
/// `Sealed` means the platform hands back bytes that the caller must persist; `Managed` means
/// the platform persisted them itself and a file would be a second copy of a secret.
pub(super) enum Vault {
    /// The whole store is encrypted as one blob the caller writes and reads back.
    #[cfg(not(target_os = "macos"))]
    Sealed,
    /// Each scope lives in a platform store, addressed by scope key.
    ///
    /// Only the target's real shape exists in its build. That also keeps a caller from naming
    /// a transform such as `seal` on a platform where that operation deliberately does not
    /// exist.
    #[cfg(target_os = "macos")]
    Managed,
}

/// Which of the two shapes this build was compiled for.
pub(super) const VAULT: Vault = {
    #[cfg(target_os = "macos")]
    {
        Vault::Managed
    }
    #[cfg(not(target_os = "macos"))]
    {
        Vault::Sealed
    }
};

#[cfg(windows)]
mod platform {
    use std::ffi::c_void;

    /// DPAPI's in/out buffer. Both fields are read by the OS, so the layout is not ours to
    /// choose.
    #[repr(C)]
    struct DataBlob {
        cb_data: u32,
        pb_data: *mut u8,
    }

    impl DataBlob {
        fn borrowed(bytes: &[u8]) -> Self {
            Self {
                cb_data: bytes.len() as u32,
                // DPAPI does not write through the input pointer; the cast is required only
                // because one C struct describes both directions.
                pb_data: bytes.as_ptr() as *mut u8,
            }
        }

        fn empty() -> Self {
            Self {
                cb_data: 0,
                pb_data: std::ptr::null_mut(),
            }
        }

        /// Copy the OS-allocated result out and hand its buffer straight back.
        ///
        /// The copy is what makes the `LocalFree` unconditional: with an owned `Vec` there is
        /// no early return between allocation and release for an error path to slip through.
        unsafe fn take(self) -> Vec<u8> {
            if self.pb_data.is_null() {
                return Vec::new();
            }
            let owned = std::slice::from_raw_parts(self.pb_data, self.cb_data as usize).to_vec();
            LocalFree(self.pb_data as *mut c_void);
            owned
        }
    }

    /// Never let DPAPI raise UI. GitDash runs Git with every prompt disabled precisely so a
    /// batch cannot wedge on a window nobody is looking at, and a credential read is inside
    /// that batch.
    const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;

    #[link(name = "crypt32")]
    extern "system" {
        fn CryptProtectData(
            data_in: *const DataBlob,
            description: *const u16,
            optional_entropy: *const DataBlob,
            reserved: *mut c_void,
            prompt_struct: *mut c_void,
            flags: u32,
            data_out: *mut DataBlob,
        ) -> i32;

        fn CryptUnprotectData(
            data_in: *const DataBlob,
            description: *mut *mut u16,
            optional_entropy: *const DataBlob,
            reserved: *mut c_void,
            prompt_struct: *mut c_void,
            flags: u32,
            data_out: *mut DataBlob,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn LocalFree(mem: *mut c_void) -> *mut c_void;
    }

    /// Domain separation. Without secondary entropy any DPAPI blob this user can produce
    /// decrypts here, so a blob from an unrelated application dropped onto the store path
    /// would be read as though GitDash had written it. It is not a secret and does not need
    /// to be — it only has to be ours.
    const ENTROPY: &[u8] = b"GitDash.credentials.v1";

    pub(crate) fn seal(plaintext: &[u8]) -> Result<Vec<u8>, String> {
        let input = DataBlob::borrowed(plaintext);
        let entropy = DataBlob::borrowed(ENTROPY);
        let mut output = DataBlob::empty();
        // SAFETY: `input` and `entropy` outlive the call, and `output` is written by the OS
        // and released inside `take`.
        let ok = unsafe {
            CryptProtectData(
                &input,
                std::ptr::null(),
                &entropy,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 {
            return Err("Windows could not encrypt the credential store".into());
        }
        Ok(unsafe { output.take() })
    }

    pub(crate) fn unseal(ciphertext: &[u8]) -> Result<Vec<u8>, String> {
        let input = DataBlob::borrowed(ciphertext);
        let entropy = DataBlob::borrowed(ENTROPY);
        let mut output = DataBlob::empty();
        // SAFETY: as above. `description` is null because we never wrote one.
        let ok = unsafe {
            CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                &entropy,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 {
            // The common causes are a store copied from another machine or user profile and a
            // truncated write. Both mean the same thing to the caller: this file cannot be
            // read here, and re-authenticating is the way forward.
            return Err(
                "this credential store was written by a different Windows user account \
                        or is damaged, so GitDash cannot read it"
                    .into(),
            );
        }
        Ok(unsafe { output.take() })
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod platform {
    /// No transform. Stated plainly rather than dressed up: there is no single mechanism a
    /// Linux desktop is guaranteed to have, and obfuscating the bytes would buy nothing but
    /// the *appearance* of protection. Confidentiality here rests entirely on the `0o600`
    /// mode that `super::restrict` sets.
    pub(crate) fn seal(plaintext: &[u8]) -> Result<Vec<u8>, String> {
        Ok(plaintext.to_vec())
    }

    pub(crate) fn unseal(ciphertext: &[u8]) -> Result<Vec<u8>, String> {
        Ok(ciphertext.to_vec())
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use std::ffi::{c_char, c_void};

    #[link(name = "Security", kind = "framework")]
    extern "C" {
        fn SecKeychainFindGenericPassword(
            keychain_or_array: *const c_void,
            service_name_length: u32,
            service_name: *const c_char,
            account_name_length: u32,
            account_name: *const c_char,
            password_length: *mut u32,
            password_data: *mut *mut c_void,
            item_ref: *mut *mut c_void,
        ) -> i32;

        fn SecKeychainAddGenericPassword(
            keychain: *const c_void,
            service_name_length: u32,
            service_name: *const c_char,
            account_name_length: u32,
            account_name: *const c_char,
            password_length: u32,
            password_data: *const c_void,
            item_ref: *mut *mut c_void,
        ) -> i32;

        fn SecKeychainItemModifyAttributesAndData(
            item_ref: *mut c_void,
            attr_list: *const c_void,
            length: u32,
            data: *const c_void,
        ) -> i32;

        fn SecKeychainItemDelete(item_ref: *mut c_void) -> i32;

        fn SecKeychainItemFreeContent(attr_list: *mut c_void, data: *mut c_void) -> i32;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFRelease(cf: *const c_void);
    }

    const ERR_SEC_SUCCESS: i32 = 0;
    const ERR_SEC_ITEM_NOT_FOUND: i32 = -25300;

    /// The service string every GitDash item shares, so `security find-generic-password -s`
    /// and Keychain Access both group them under one recognizable name.
    #[cfg(not(test))]
    const SERVICE: &str = "GitDash";

    /// A temporary index path cannot isolate a managed secret. Unit tests therefore use a
    /// separate Keychain service and can never replace or erase a production GitDash item.
    #[cfg(test)]
    const SERVICE: &str = "GitDash Tests";

    /// Read one scope's secret, or `None` when the keychain has no item for it.
    pub(crate) fn read(scope: &str) -> Result<Option<String>, String> {
        let mut length: u32 = 0;
        let mut data: *mut c_void = std::ptr::null_mut();
        // SAFETY: both string pointers outlive the call; the returned buffer is released by
        // `SecKeychainItemFreeContent` before this function returns.
        let status = unsafe {
            SecKeychainFindGenericPassword(
                std::ptr::null(),
                SERVICE.len() as u32,
                SERVICE.as_ptr() as *const c_char,
                scope.len() as u32,
                scope.as_ptr() as *const c_char,
                &mut length,
                &mut data,
                std::ptr::null_mut(),
            )
        };
        if status == ERR_SEC_ITEM_NOT_FOUND {
            return Ok(None);
        }
        if status != ERR_SEC_SUCCESS {
            return Err(format!(
                "the macOS keychain refused the read (status {status})"
            ));
        }
        if data.is_null() && length != 0 {
            return Err(
                "the macOS keychain returned a password length without password data".into(),
            );
        }
        // Rust requires a non-null slice pointer even when its length is zero. Keychain items
        // created outside GitDash can be empty, so handle that shape before forming a slice.
        let secret = if data.is_null() {
            Vec::new()
        } else {
            unsafe { std::slice::from_raw_parts(data as *const u8, length as usize) }.to_vec()
        };
        if !data.is_null() {
            unsafe { SecKeychainItemFreeContent(std::ptr::null_mut(), data) };
        }
        String::from_utf8(secret)
            .map(Some)
            .map_err(|_| "the stored credential is not valid UTF-8".into())
    }

    /// Add or replace one scope's secret.
    pub(crate) fn write(scope: &str, secret: &str) -> Result<(), String> {
        let mut item: *mut c_void = std::ptr::null_mut();
        let mut length: u32 = 0;
        let mut data: *mut c_void = std::ptr::null_mut();
        // An add on an existing item fails with errSecDuplicateItem, so look first and take
        // the modify path when something is already there.
        // SAFETY: string pointers outlive the call; `item` is released below.
        let found = unsafe {
            SecKeychainFindGenericPassword(
                std::ptr::null(),
                SERVICE.len() as u32,
                SERVICE.as_ptr() as *const c_char,
                scope.len() as u32,
                scope.as_ptr() as *const c_char,
                &mut length,
                &mut data,
                &mut item,
            )
        };
        if found == ERR_SEC_SUCCESS {
            unsafe { SecKeychainItemFreeContent(std::ptr::null_mut(), data) };
            let status = unsafe {
                SecKeychainItemModifyAttributesAndData(
                    item,
                    std::ptr::null(),
                    secret.len() as u32,
                    secret.as_ptr() as *const c_void,
                )
            };
            unsafe { CFRelease(item) };
            return if status == ERR_SEC_SUCCESS {
                Ok(())
            } else {
                Err(format!(
                    "the macOS keychain refused the update (status {status})"
                ))
            };
        }
        if found != ERR_SEC_ITEM_NOT_FOUND {
            return Err(format!(
                "the macOS keychain refused the update lookup (status {found})"
            ));
        }

        let status = unsafe {
            SecKeychainAddGenericPassword(
                std::ptr::null(),
                SERVICE.len() as u32,
                SERVICE.as_ptr() as *const c_char,
                scope.len() as u32,
                scope.as_ptr() as *const c_char,
                secret.len() as u32,
                secret.as_ptr() as *const c_void,
                std::ptr::null_mut(),
            )
        };
        if status == ERR_SEC_SUCCESS {
            Ok(())
        } else {
            Err(format!(
                "the macOS keychain refused the write (status {status})"
            ))
        }
    }

    /// Remove one scope's item. A scope that was never stored is already in the requested
    /// state, so it is not an error.
    pub(crate) fn erase(scope: &str) -> Result<(), String> {
        let mut item: *mut c_void = std::ptr::null_mut();
        let mut length: u32 = 0;
        let mut data: *mut c_void = std::ptr::null_mut();
        // SAFETY: as in `write`.
        let found = unsafe {
            SecKeychainFindGenericPassword(
                std::ptr::null(),
                SERVICE.len() as u32,
                SERVICE.as_ptr() as *const c_char,
                scope.len() as u32,
                scope.as_ptr() as *const c_char,
                &mut length,
                &mut data,
                &mut item,
            )
        };
        if found == ERR_SEC_ITEM_NOT_FOUND {
            return Ok(());
        }
        if found != ERR_SEC_SUCCESS {
            return Err(format!(
                "the macOS keychain refused the lookup (status {found})"
            ));
        }
        unsafe { SecKeychainItemFreeContent(std::ptr::null_mut(), data) };
        let status = unsafe { SecKeychainItemDelete(item) };
        unsafe { CFRelease(item) };
        if status == ERR_SEC_SUCCESS {
            Ok(())
        } else {
            Err(format!(
                "the macOS keychain refused the delete (status {status})"
            ))
        }
    }
}

#[cfg(not(target_os = "macos"))]
pub(super) use platform::{seal, unseal};

#[cfg(target_os = "macos")]
pub(super) use platform::{erase, read, write};

/// Narrow a file to its owner wherever the platform expresses that in the mode bits.
///
/// On Windows this is deliberately a no-op: the file's confidentiality comes from DPAPI, not
/// from its ACL, so there is nothing here to get wrong. That is the difference from
/// `agent-keys.json`, which has no transform and therefore has nothing at all on Windows.
#[cfg(unix)]
pub(super) fn restrict(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
}

#[cfg(windows)]
pub(super) fn restrict(_path: &Path) {}

#[cfg(test)]
mod tests {
    /// A round trip through the real platform mechanism. This is the one assertion worth
    /// making here: a hand-written `extern` block that compiles proves nothing about whether
    /// the arguments are in the right order, and getting that wrong would corrupt every
    /// stored credential silently.
    #[cfg(not(target_os = "macos"))]
    #[test]
    fn sealed_bytes_come_back_exactly() {
        let secret = b"gho_0123456789abcdef \xf0\x9f\x94\x91 trailing";
        assert_eq!(
            super::unseal(&super::seal(secret).unwrap()).unwrap(),
            secret
        );
        // Reachable: erasing the last credential writes an empty store.
        assert_eq!(super::unseal(&super::seal(b"").unwrap()).unwrap(), b"");
    }
}

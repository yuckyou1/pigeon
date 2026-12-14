use crate::contacts::{DataError, DataResult};
use zeroize::Zeroizing;

pub trait CredentialStore {
    fn put(&self, slot: &str, password: &str) -> DataResult<()>;
    fn get(&self, slot: &str) -> DataResult<Option<Zeroizing<String>>>;
    fn remove(&self, slot: &str) -> DataResult<()>;
}
pub struct NativeCredentials;

#[cfg(windows)]
mod windows {
    use super::*;
    use std::ptr::{NonNull, null_mut};
    use windows_sys::Win32::{
        Foundation::{ERROR_NOT_FOUND, GetLastError},
        Security::Credentials::{
            CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree,
            CredReadW, CredWriteW,
        },
    };
    use zeroize::Zeroize;

    const MAX_PASSWORD_BYTES: usize = 1024;

    fn target(slot: &str) -> DataResult<Vec<u16>> {
        let id = uuid::Uuid::parse_str(slot).map_err(|_| DataError::CredentialUnavailable)?;
        Ok(format!("Pigeon/io.github.yuckyou1.pigeon/{id}")
            .encode_utf16()
            .chain([0])
            .collect())
    }

    struct Buffer(NonNull<CREDENTIALW>);
    impl Drop for Buffer {
        fn drop(&mut self) {
            // SAFETY: CredReadW supplied this allocation and transfers ownership to the caller.
            unsafe {
                let credential = self.0.as_mut();
                let size = credential.CredentialBlobSize as usize;
                if !credential.CredentialBlob.is_null() && (1..=MAX_PASSWORD_BYTES).contains(&size)
                {
                    std::slice::from_raw_parts_mut(credential.CredentialBlob, size).zeroize();
                }
                CredFree(self.0.as_ptr().cast());
            }
        }
    }

    impl CredentialStore for NativeCredentials {
        fn put(&self, slot: &str, password: &str) -> DataResult<()> {
            let mut target = target(slot)?;
            let mut bytes = Zeroizing::new(password.as_bytes().to_owned());
            if bytes.is_empty() || bytes.len() > MAX_PASSWORD_BYTES {
                return Err(DataError::InvalidField);
            }
            let credential = CREDENTIALW {
                Type: CRED_TYPE_GENERIC,
                TargetName: target.as_mut_ptr(),
                CredentialBlobSize: bytes.len() as u32,
                CredentialBlob: bytes.as_mut_ptr(),
                Persist: CRED_PERSIST_LOCAL_MACHINE,
                ..Default::default()
            };
            // SAFETY: The structure and its target and blob remain valid through this synchronous call.
            if unsafe { CredWriteW(&credential, 0) } == 0 {
                Err(DataError::CredentialUnavailable)
            } else {
                Ok(())
            }
        }
        fn get(&self, slot: &str) -> DataResult<Option<Zeroizing<String>>> {
            let target = target(slot)?;
            let mut credential = null_mut();
            // SAFETY: target is NUL-terminated and credential is writable storage for the result pointer.
            if unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut credential) } == 0 {
                return if unsafe { GetLastError() } == ERROR_NOT_FOUND {
                    Ok(None)
                } else {
                    Err(DataError::CredentialUnavailable)
                };
            }
            let buffer = Buffer(NonNull::new(credential).ok_or(DataError::CredentialUnavailable)?);
            // SAFETY: buffer owns a valid CREDENTIALW until CredFree in Drop.
            let credential = unsafe { buffer.0.as_ref() };
            if credential.CredentialBlob.is_null()
                || !(1..=MAX_PASSWORD_BYTES).contains(&(credential.CredentialBlobSize as usize))
            {
                return Err(DataError::CredentialUnavailable);
            }
            // SAFETY: The Win32 API reports the length of the live credential blob in bytes.
            let bytes = unsafe {
                std::slice::from_raw_parts(
                    credential.CredentialBlob,
                    credential.CredentialBlobSize as usize,
                )
            };
            let password =
                std::str::from_utf8(bytes).map_err(|_| DataError::CredentialUnavailable)?;
            Ok(Some(Zeroizing::new(password.to_owned())))
        }
        fn remove(&self, slot: &str) -> DataResult<()> {
            let target = target(slot)?;
            // SAFETY: target is a live NUL-terminated generic credential name.
            if unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) } == 0
                && unsafe { GetLastError() } != ERROR_NOT_FOUND
            {
                return Err(DataError::CredentialUnavailable);
            }
            Ok(())
        }
    }
}

#[cfg(not(windows))]
impl CredentialStore for NativeCredentials {
    fn put(&self, _: &str, _: &str) -> DataResult<()> {
        Err(DataError::CredentialUnavailable)
    }
    fn get(&self, _: &str) -> DataResult<Option<Zeroizing<String>>> {
        Err(DataError::CredentialUnavailable)
    }
    fn remove(&self, _: &str) -> DataResult<()> {
        Err(DataError::CredentialUnavailable)
    }
}

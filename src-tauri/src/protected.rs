//! DPAPI storage for LTV Drop, scoped to the current Windows user.
use std::{ptr, slice};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    },
};
use zeroize::{Zeroize, Zeroizing};

// Domain separation, not a secret. Only open data protected for this purpose.
const PURPOSE: &[u8] = b"ru.leadertv.drop/cookies/v1";

fn blob(bytes: &[u8]) -> Option<CRYPT_INTEGER_BLOB> {
    Some(CRYPT_INTEGER_BLOB {
        cbData: bytes.len().try_into().ok()?,
        pbData: bytes.as_ptr().cast_mut(),
    })
}

pub fn seal(data: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    transform(data, false)
}

pub fn open(data: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    transform(data, true)
}

fn transform(data: &[u8], decrypt: bool) -> Option<Zeroizing<Vec<u8>>> {
    if data.is_empty() {
        return None;
    }
    let input = blob(data)?;
    let entropy = blob(PURPOSE)?;
    let mut output = CRYPT_INTEGER_BLOB::default();
    // Both inputs are read-only and live for the duration of the call.
    // We deliberately omit CRYPTPROTECT_LOCAL_MACHINE.
    unsafe {
        let success = if decrypt {
            CryptUnprotectData(
                &input,
                ptr::null_mut(),
                &entropy,
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptProtectData(
                &input,
                ptr::null(),
                &entropy,
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if success == 0 || output.pbData.is_null() {
            return None;
        }
        // DPAPI returns a LocalAlloc buffer. Wipe it before releasing it.
        let bytes = slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let result = Zeroizing::new(bytes.to_vec());
        bytes.zeroize();
        LocalFree(output.pbData.cast());
        Some(result)
    }
}

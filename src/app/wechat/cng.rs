//! Wire compatibility with Tencent's image CDN. Use Windows CNG for all primitives.
use super::{Error, Result};
use std::ptr;
use windows_sys::Win32::Security::Cryptography::*;

fn check(status: i32) -> Result<()> {
    if status < 0 {
        Err(Error::Media)
    } else {
        Ok(())
    }
}

struct Algorithm(BCRYPT_ALG_HANDLE);
impl Algorithm {
    fn open(name: windows_sys::core::PCWSTR) -> Result<Self> {
        let mut handle = ptr::null_mut();
        // SAFETY: only called with NUL-terminated algorithm names below.
        unsafe {
            check(BCryptOpenAlgorithmProvider(
                &mut handle,
                name,
                ptr::null(),
                0,
            ))?;
        }
        Ok(Self(handle))
    }
}
impl Drop for Algorithm {
    fn drop(&mut self) {
        // SAFETY: sole owner of the open provider.
        unsafe {
            BCryptCloseAlgorithmProvider(self.0, 0);
        }
    }
}

pub(super) fn random_key() -> Result<[u8; 16]> {
    let mut key = [0; 16];
    // SAFETY: the system provider fills the entire writable key buffer.
    unsafe {
        check(BCryptGenRandom(
            ptr::null_mut(),
            key.as_mut_ptr(),
            16,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        ))?;
    }
    Ok(key)
}

pub(super) fn upload_checksum(input: &[u8]) -> Result<[u8; 16]> {
    let alg = Algorithm::open(BCRYPT_MD5_ALGORITHM)?;
    let mut hash = [0; 16];
    let len = u32::try_from(input.len()).map_err(|_| Error::Media)?;
    // SAFETY: unkeyed MD5, required only as a CDN metadata field.
    unsafe {
        check(BCryptHash(
            alg.0,
            ptr::null(),
            0,
            input.as_ptr(),
            len,
            hash.as_mut_ptr(),
            16,
        ))?;
    }
    Ok(hash)
}

pub(super) fn crypt(key: &[u8; 16], input: &[u8], encrypt: bool) -> Result<Vec<u8>> {
    let alg = Algorithm::open(BCRYPT_AES_ALGORITHM)?;
    let mut handle = ptr::null_mut();
    let len = u32::try_from(input.len()).map_err(|_| Error::Media)?;
    let cap = len.checked_add(16).ok_or(Error::Media)?;
    let mut output = vec![0; cap as usize];
    let mut written = 0;
    // SAFETY: CNG owns the key object until DestroyKey. ECB needs no IV and
    // the output includes room for one complete PKCS#7 block.
    unsafe {
        check(BCryptSetProperty(
            alg.0,
            BCRYPT_CHAINING_MODE,
            BCRYPT_CHAIN_MODE_ECB.cast(),
            (("ChainingModeECB".len() + 1) * 2) as u32,
            0,
        ))?;
        check(BCryptGenerateSymmetricKey(
            alg.0,
            &mut handle,
            ptr::null_mut(),
            0,
            key.as_ptr(),
            16,
            0,
        ))?;
        let op = if encrypt {
            BCryptEncrypt
        } else {
            BCryptDecrypt
        };
        let result = op(
            handle,
            input.as_ptr(),
            len,
            ptr::null(),
            ptr::null_mut(),
            0,
            output.as_mut_ptr(),
            cap,
            &mut written,
            BCRYPT_BLOCK_PADDING,
        );
        BCryptDestroyKey(handle);
        check(result)?;
    }
    output.truncate(written as usize);
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cdn_padding_and_metadata() {
        assert_eq!(
            upload_checksum(b"abc").unwrap(),
            [
                0x90, 0x01, 0x50, 0x98, 0x3c, 0xd2, 0x4f, 0xb0, 0xd6, 0x96, 0x3f, 0x7d, 0x28, 0xe1,
                0x7f, 0x72
            ]
        );
        let key = random_key().unwrap();
        for len in [1, 15, 16, 17, 2048] {
            let data = vec![7; len];
            let ciphertext = crypt(&key, &data, true).unwrap();
            assert_eq!(ciphertext.len(), (len / 16 + 1) * 16);
            assert_eq!(crypt(&key, &ciphertext, false).unwrap(), data);
        }
    }
}

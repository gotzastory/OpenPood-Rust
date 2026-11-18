#[cfg(windows)]
mod imp {
    use base64::engine::general_purpose::STANDARD;
    use base64::Engine;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{GetLastError, HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    fn string_to_blob(text: &str) -> CRYPT_INTEGER_BLOB {
        let bytes = text.as_bytes();
        CRYPT_INTEGER_BLOB {
            cbData: bytes.len() as u32,
            pbData: bytes.as_ptr() as *mut u8,
        }
    }

    pub fn encrypt_string(plain: &str) -> Result<String, String> {
        if plain.is_empty() {
            return Ok(String::new());
        }
        let input = string_to_blob(plain);
        let mut output = CRYPT_INTEGER_BLOB::default();
        unsafe {
            CryptProtectData(
                &input,
                PCWSTR::null(),
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
            .map_err(|_| format!("เข้ารหัสไม่สำเร็จ ({:?})", GetLastError()))?;
            let slice = std::slice::from_raw_parts(output.pbData, output.cbData as usize);
            let encoded = STANDARD.encode(slice);
            let _ = LocalFree(Some(HLOCAL(output.pbData as _)));
            Ok(encoded)
        }
    }

    pub fn decrypt_string(stored: &str) -> Result<String, String> {
        if stored.is_empty() {
            return Ok(String::new());
        }
        let mut bytes = STANDARD
            .decode(stored)
            .map_err(|_| "เข้ารหัส API key ไม่ถูกต้อง".to_string())?;
        let input = CRYPT_INTEGER_BLOB {
            cbData: bytes.len() as u32,
            pbData: bytes.as_mut_ptr(),
        };
        let mut output = CRYPT_INTEGER_BLOB::default();
        unsafe {
            CryptUnprotectData(
                &input,
                None,
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
            .map_err(|_| String::new())?;
            let slice = std::slice::from_raw_parts(output.pbData, output.cbData as usize);
            let text = String::from_utf8_lossy(slice).into_owned();
            let _ = LocalFree(Some(HLOCAL(output.pbData as _)));
            Ok(text)
        }
    }

    pub fn encryption_available() -> bool {
        true
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn encrypt_string(_plain: &str) -> Result<String, String> {
        Err("DPAPI is only available on Windows".into())
    }
    pub fn decrypt_string(_stored: &str) -> Result<String, String> {
        Ok(String::new())
    }
    pub fn encryption_available() -> bool {
        false
    }
}

pub use imp::{decrypt_string, encrypt_string, encryption_available};

pub fn decrypt_api_key(stored: &str) -> String {
    decrypt_string(stored).unwrap_or_default()
}

pub fn encrypt_api_key(api_key: &str) -> Result<String, String> {
    if api_key.is_empty() {
        return Ok(String::new());
    }
    if !encryption_available() {
        return Err(
            "ระบบเข้ารหัส API key ยังไม่พร้อม จึงไม่บันทึก key — กรุณาลองใหม่".into(),
        );
    }
    encrypt_string(api_key).map_err(|_| {
        "เข้ารหัส API key ไม่สำเร็จ จึงไม่บันทึก key — กรุณาลองใหม่".into()
    })
}

pub fn encrypt_blob(plain: &str) -> Result<Vec<u8>, String> {
    if !encryption_available() {
        return Err("ระบบเข้ารหัสประวัติยังไม่พร้อม".into());
    }
    let encoded = encrypt_string(plain)?;
    Ok(encoded.into_bytes())
}

pub fn decrypt_blob(data: &[u8]) -> Result<String, String> {
    let stored = std::str::from_utf8(data).map_err(|_| "invalid ciphertext".to_string())?;
    decrypt_string(stored)
}
use std::sync::atomic::AtomicBool;

use reqwest::Client;

use crate::storage::settings::AppSettings;

use super::llm::chat_complete;

const POLISH_SYSTEM: &str = "คุณคือตัวช่วยเก็บงานข้อความที่ถอดเสียงมาจากการพูด\n\
บริบทที่จะใช้ข้อความนี้: ข้อความทั่วไป\n\
ตัดคำอุทาน/คำติดปากที่เหลือ (อืมม, เอ่ออ, อ่า, um, uh) ใส่วรรคตอนให้เหมาะสม แก้ไวยากรณ์เล็กน้อยที่ผิดจากการพูด\n\
ห้ามเปลี่ยนความหมาย ห้ามเพิ่มเนื้อหาใหม่ ห้ามแปลภาษา — คงเฉพาะภาษาไทยและอังกฤษตามที่พูด (อย่าแปลงเป็นภาษาอื่น)\n\
ตอบเฉพาะข้อความที่แก้แล้วเท่านั้น ห้ามใส่คำอธิบายหรือ prefix ใดๆ เพิ่ม";

pub async fn polish_text(
    client: &Client,
    text: &str,
    settings: &AppSettings,
    abort: &AtomicBool,
) -> String {
    if text.trim().is_empty() {
        return text.to_string();
    }
    match chat_complete(client, settings, POLISH_SYSTEM, text, abort).await {
        Ok(result) if !result.trim().is_empty() => result,
        _ => text.to_string(),
    }
}
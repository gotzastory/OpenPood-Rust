use std::sync::atomic::AtomicBool;

use reqwest::Client;

use crate::storage::app_profiles::{AppCategory, PolishTone};
use crate::storage::settings::AppSettings;

use super::llm::chat_complete;

pub fn build_polish_system_prompt(category: AppCategory, tone: PolishTone) -> String {
    format!(
        "คุณคือตัวช่วยเก็บงานข้อความที่ถอดเสียงมาจากการพูด\n\
บริบทที่จะใช้ข้อความนี้: {}\n\
{}\n\
ตัดคำอุทาน/คำติดปากที่เหลือ (อืมม, เอ่ออ, อ่า, um, uh) ใส่วรรคตอนให้เหมาะสม แก้ไวยากรณ์เล็กน้อยที่ผิดจากการพูด\n\
ห้ามเปลี่ยนความหมาย ห้ามเพิ่มเนื้อหาใหม่ ห้ามแปลภาษา — คงเฉพาะภาษาไทยและอังกฤษตามที่พูด (อย่าแปลงเป็นภาษาอื่น)\n\
ตอบเฉพาะข้อความที่แก้แล้วเท่านั้น ห้ามใส่คำอธิบายหรือ prefix ใดๆ เพิ่ม",
        category.prompt_context(),
        tone.prompt_guidance()
    )
}

pub async fn polish_text(
    client: &Client,
    text: &str,
    settings: &AppSettings,
    category: AppCategory,
    tone: PolishTone,
    abort: &AtomicBool,
) -> String {
    if text.trim().is_empty() {
        return text.to_string();
    }
    let system_prompt = build_polish_system_prompt(category, tone);
    match chat_complete(client, settings, &system_prompt, text, abort).await {
        Ok(result) if !result.trim().is_empty() => result,
        _ => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_reflects_app_category_and_tone() {
        let email_formal = build_polish_system_prompt(AppCategory::Email, PolishTone::Formal);
        assert!(email_formal.contains("อีเมล"));
        assert!(email_formal.contains("เป็นทางการ"));

        let code_concise = build_polish_system_prompt(AppCategory::Code, PolishTone::Concise);
        assert!(code_concise.contains("โค้ด"));
        assert!(code_concise.contains("กระชับ"));

        let general = build_polish_system_prompt(AppCategory::General, PolishTone::Default);
        assert!(general.contains("ข้อความทั่วไป"));
    }
}

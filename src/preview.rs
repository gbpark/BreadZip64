use anyhow::{Result, bail};

pub enum PreviewData {
    Text(String),
    Image(egui::ColorImage),
}

pub fn render_preview(name: &str, bytes: Vec<u8>) -> Result<PreviewData> {
    if let Ok(format) = image::guess_format(&bytes) {
        let mut r = image::ImageReader::with_format(std::io::Cursor::new(bytes), format);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(8192);
        limits.max_image_height = Some(8192);
        limits.max_alloc = Some(96 << 20);
        r.limits(limits);
        let decoded = r.decode()?;
        let scaled = if decoded.width() > 1450 || decoded.height() > 940 {
            decoded.thumbnail(1450, 940)
        } else {
            decoded
        };
        let image = scaled.to_rgba8();
        return Ok(PreviewData::Image(
            egui::ColorImage::from_rgba_unmultiplied(
                [image.width() as _, image.height() as _],
                image.as_raw(),
            ),
        ));
    }
    if bytes.contains(&0) && !bytes.starts_with(&[255, 254]) && !bytes.starts_with(&[254, 255]) {
        bail!("이 형식은 미리 볼 수 없습니다. 파일을 실행하지 않았습니다.\n{name}")
    }

    const TEXT_LIMIT: usize = 128 * 1024;
    let slice = &bytes[..bytes.len().min(TEXT_LIMIT)];
    let mut body = if let Some((enc, bom)) = encoding_rs::Encoding::for_bom(slice) {
        enc.decode(&slice[bom..]).0.into_owned()
    } else {
        match std::str::from_utf8(slice) {
            Ok(s) => s.to_owned(),
            Err(e) if e.error_len().is_none() && slice.len() != bytes.len() => {
                String::from_utf8_lossy(&slice[..e.valid_up_to()]).into_owned()
            }
            _ => encoding_rs::EUC_KR.decode(slice).0.into_owned(),
        }
    };
    if bytes.len() > slice.len() {
        body.push_str("\n… 이후 내용은 압축을 풀어 확인하세요.");
    }
    if body.is_empty() {
        body = "(빈 파일)".into();
    }
    Ok(PreviewData::Text(body))
}

use super::*;
use image::{codecs::jpeg::JpegEncoder, DynamicImage, ImageDecoder, ImageReader, Limits};
use std::io::Cursor;

pub(super) const PREVIEW_LIMIT: u64 = 32 * 1024 * 1024;
static DECODER: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn scaled(bytes: &[u8], edge: u32) -> Reply<Vec<u8>> {
    let _guard = DECODER.lock().map_err(|_| "图片处理已中断")?;
    let invalid = "无法预览此图片，文件可能过大或已损坏";
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| invalid)?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(128 * 1024 * 1024);
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(|_| invalid)?;
    if decoder.total_bytes() > 96 * 1024 * 1024 {
        return Err(invalid.into());
    }
    let orientation = decoder.orientation().map_err(|_| invalid)?;
    let mut image = DynamicImage::from_decoder(decoder).map_err(|_| invalid)?;
    if image.width().max(image.height()) > edge {
        image = image.thumbnail(edge, edge);
    }
    image.apply_orientation(orientation);
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, 85)
        .encode_image(&image.to_rgb8())
        .map_err(|_| invalid)?;
    Ok(out)
}

// Reuse the sender's bounded preview so the original is only decoded once.
fn inline_thumbnail(preview: &[u8]) -> Option<Vec<u8>> {
    let image = image::load_from_memory_with_format(preview, image::ImageFormat::Jpeg).ok()?;
    for edge in [320, 192, 96] {
        let mut jpeg = Vec::new();
        let small = image.thumbnail(edge.min(image.width()), edge.min(image.height()));
        JpegEncoder::new_with_quality(&mut jpeg, 68)
            .encode_image(&small.to_rgb8())
            .ok()?;
        if jpeg.len() <= 12 * 1024 {
            return Some(jpeg);
        }
    }
    None
}

pub(super) fn stage_image(
    client: &Client,
    peers: &[String],
    input: impl Read,
    size: u64,
    name: String,
) -> Reply<String> {
    if size > PREVIEW_LIMIT {
        return client
            .stage(peers, input, size, name, true)
            .map_err(explain);
    }
    let mut bytes = Vec::new();
    input
        .take(size + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "无法读取图片")?;
    let preview = scaled(&bytes, 1600).ok();
    let thumbnail = preview.as_deref().and_then(inline_thumbnail);
    let id = client
        .stage_with_thumbnail(
            peers,
            Cursor::new(&bytes),
            size,
            name,
            true,
            thumbnail.as_deref(),
        )
        .map_err(explain)?;
    // The encrypted upload spool is removed after delivery. Keep only a local reduced preview.
    if let (Ok(path), Some(data)) = (client.outgoing_preview(&id), preview) {
        let _ = std::fs::write(path, data);
    }
    Ok(id)
}

fn render(input: impl Read, thumbnail: bool) -> Reply<String> {
    let mut bytes = Vec::new();
    input
        .take(PREVIEW_LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "图片读取失败")?;
    if bytes.len() as u64 > PREVIEW_LIMIT {
        return Err("图片超过 32 MiB，请另存后查看".into());
    }
    let mime = image_format(&bytes).ok_or("无法识别图片格式")?;
    if thumbnail || bytes.len() > 8 * 1024 * 1024 {
        let data = scaled(&bytes, if thumbnail { 360 } else { 2048 })?;
        return Ok(format!("data:image/jpeg;base64,{}", STANDARD.encode(data)));
    }
    Ok(format!(
        "data:image/{mime};base64,{}",
        STANDARD.encode(bytes)
    ))
}

#[tauri::command]
pub async fn preview_selection(
    app: AppHandle,
    webview: Webview,
    id: ResourceId,
    thumbnail: bool,
) -> Reply<String> {
    let item = webview
        .resources_table()
        .get::<PickedAttachment>(id)
        .map_err(|_| "请选择图片")?;
    if !item.image {
        return Err("请选择图片".into());
    }
    tokio::task::spawn_blocking(move || {
        let mut options = OpenOptions::new();
        options.read(true);
        let input = app
            .fs()
            .open(item.path.clone(), options)
            .map_err(|_| "无法读取所选图片")?;
        render(input, thumbnail)
    })
    .await
    .map_err(|_| "预览中断")?
}

#[tauri::command]
pub async fn preview_image(runtime: Runtime<'_>, id: String, thumbnail: bool) -> Reply<String> {
    let client = runtime.current();
    tokio::task::spawn_blocking(move || {
        let path = match client.saved_file(&id) {
            Ok(file) if file.image => file.path,
            Ok(_) => return Err("所选文件不是图片".into()),
            Err(_) => {
                if let Some(bytes) = client.incoming_thumbnail(&id).map_err(explain)? {
                    // Decode peer input with the same limits as a full image, never pass arbitrary bytes to the WebView.
                    let jpeg = scaled(&bytes, 320)?;
                    return Ok(format!("data:image/jpeg;base64,{}", STANDARD.encode(jpeg)));
                }
                client.outgoing_preview(&id).map_err(explain)?
            }
        };
        render(
            File::open(path).map_err(|_| "本机没有此图片的预览")?,
            thumbnail,
        )
    })
    .await
    .map_err(|_| "预览中断")?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn thumbnail_is_bounded_and_decodable() {
        let mut bytes = Vec::new();
        JpegEncoder::new(&mut bytes)
            .encode_image(&image::RgbImage::new(720, 360))
            .unwrap();
        let inline = inline_thumbnail(&bytes).unwrap();
        assert!(inline.len() <= 12 * 1024);
        assert_eq!(image::load_from_memory(&inline).unwrap().width(), 320);
        let small = scaled(&bytes, 360).unwrap();
        let decoded = image::load_from_memory(&small).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (360, 180));
        assert!(render(Cursor::new(b"invalid"), true).is_err());
    }
}

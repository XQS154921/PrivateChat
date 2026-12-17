use super::*;
use std::{
    collections::HashMap,
    fs::File,
    io::{self, Write},
};
use zip::{write::SimpleFileOptions, ZipWriter};

#[derive(Serialize, Debug, Default)]
pub struct ExportSummary {
    chats: usize,
    messages: usize,
    files: usize,
    skipped: usize,
}

fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn header(out: &mut impl Write, title: &str) -> io::Result<()> {
    write!(
        out,
        r#"<!doctype html><html lang="zh-CN"><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'">
<title>{title}</title><style>
body{{font:16px/1.6 system-ui,sans-serif;max-width:48rem;margin:2rem auto;padding:0 1rem;background:#f3f6fc;color:#172438;overflow-wrap:anywhere}}
article,li{{background:white;border-radius:14px;padding:12px 16px;margin:12px 0}}
.mine{{background:#e1edff;margin-left:12%}} small{{color:#455871}} p{{white-space:pre-wrap;margin:.3rem 0}}a{{color:#1750ac}} ul{{padding:0;list-style:none}}
</style><body><h1>{title}</h1>"#
    )
}

fn archive_error(_: zip::result::ZipError) -> Error {
    Error::Input("生成压缩包失败，请检查剩余空间并重试")
}

impl Client {
    pub fn has_messages(&self) -> Result<bool> {
        Ok(self
            .db()?
            .query_row("SELECT EXISTS(SELECT 1 FROM messages)", [], |r| r.get(0))?)
    }

    // A separate WAL reader keeps the export consistent without holding the inbox mutex.
    pub fn export_chats(&self, output: impl Write, include_files: bool) -> Result<ExportSummary> {
        let mut db = Connection::open_with_flags(
            self.dir.join("private-chat.sqlite"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        let snapshot = db.transaction()?;
        let mut result = ExportSummary::default();
        let mut zip = ZipWriter::new_stream(output);
        let options =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        let mut exported = HashMap::new();
        if include_files {
            let mut files = snapshot.prepare(
                "SELECT f.id,m.seq,m.body,f.descriptor FROM files f JOIN messages m ON m.file=f.id
                 WHERE f.outgoing=0 AND f.state IN ('received','saved') ORDER BY m.seq",
            )?;
            let mut rows = files.query([])?;
            while let Some(row) = rows.next()? {
                let id: String = row.get(0)?;
                if exported.contains_key(&id) || Uuid::parse_str(&id).is_err() {
                    continue;
                }
                let path = self.path(&id, "received");
                if !path.symlink_metadata().is_ok_and(|meta| meta.is_file()) {
                    continue;
                }
                let Ok(mut file) = File::open(path) else {
                    continue;
                };
                #[derive(Deserialize)]
                struct Size {
                    size: u64,
                }
                let expected = serde_json::from_slice::<Size>(&row.get::<_, Vec<u8>>(3)?)?.size;
                if file.metadata()?.len() != expected {
                    continue;
                }
                // Use an internal numeric path; a peer's file name never becomes a path or URL.
                let body: String = row.get(2)?;
                let ext = body
                    .rsplit_once('.')
                    .map(|(_, ext)| ext)
                    .filter(|ext| {
                        (1..=12).contains(&ext.len())
                            && ext.bytes().all(|c| c.is_ascii_alphanumeric())
                    })
                    .unwrap_or("bin");
                let entry = format!("files/{}.{}", row.get::<_, i64>(1)?, ext);
                zip.start_file(
                    &entry,
                    options
                        .large_file(expected >= 0xff00_0000)
                        .compression_level(Some(1)),
                )
                .map_err(archive_error)?;
                if io::copy(&mut file, &mut zip)? != expected {
                    return Err(Error::Input("附件在导出期间发生变化，请重新导出"));
                }
                exported.insert(id, entry);
            }
        }
        result.files = exported.len();
        let mut index = Vec::new();
        header(&mut index, "聊天记录")?;
        writeln!(index, "<p>按本机时间显示，附件位于 files 文件夹。</p><ul>")?;
        let mut peers = snapshot.prepare("SELECT peer,label FROM contacts WHERE EXISTS(SELECT 1 FROM messages WHERE messages.peer=contacts.peer) ORDER BY label,peer")?;
        let mut chats = peers.query([])?;
        let mut query = snapshot.prepare(
            "SELECT mine,body,datetime(at,'unixepoch','localtime'),m.file,coalesce(f.state,m.state),m.expires
             FROM messages m LEFT JOIN files f ON m.file=f.id WHERE peer=? ORDER BY seq")?;
        let now = now();
        while let Some(chat) = chats.next()? {
            let peer: String = chat.get(0)?;
            let label = escape(&chat.get::<_, String>(1)?);
            result.chats += 1;
            let page = format!("chats/{}.html", result.chats);
            zip.start_file(&page, options).map_err(archive_error)?;
            header(&mut zip, &label)?;
            writeln!(zip, r#"<a href="../index.html">全部会话</a>"#)?;
            let mut messages = query.query([peer])?;
            let mut count = 0;
            while let Some(row) = messages.next()? {
                count += 1;
                let mine: bool = row.get(0)?;
                let (class, from) = if mine {
                    ("mine", "我")
                } else {
                    ("peer", label.as_str())
                };
                let body = escape(&row.get::<_, String>(1)?);
                let date: String = row.get(2)?;
                let state: String = row.get(4)?;
                let status = match state.as_str() {
                    "queued" | "staged" if row.get::<_, i64>(5)? <= now => " · 已过期",
                    "queued" | "staged" => " · 未发送",
                    "revoked" => " · 已撤销",
                    "gone" | "expired" => " · 已失效",
                    _ => "",
                };
                writeln!(
                    zip,
                    "<article class='{class}'><small>{from} · {date}{status}</small>"
                )?;
                if let Some(id) = row.get::<_, Option<String>>(3)? {
                    if let Some(entry) = exported.get(&id) {
                        writeln!(
                            zip,
                            "<p>附件 · <a download href='../{entry}'>{body}</a></p>"
                        )?;
                    } else {
                        result.skipped += 1;
                        let reason = if !include_files {
                            "未选择导出附件"
                        } else if mine {
                            "发送端不保留原件"
                        } else if matches!(state.as_str(), "received" | "saved") {
                            "本机文件缺失或不完整"
                        } else {
                            "未完整接收"
                        };
                        writeln!(zip, "<p>附件 · {body}</p><small>{reason}</small>")?;
                    }
                } else {
                    writeln!(zip, "<p>{body}</p>")?;
                }
                writeln!(zip, "</article>")?;
            }
            writeln!(zip, "</body></html>")?;
            result.messages += count;
            writeln!(
                index,
                "<li><a href='{page}'>{label}</a> · {count} 条消息</li>"
            )?;
        }
        writeln!(index, "</ul><p>共 {} 个会话，{} 条消息，{} 个附件。另有 {} 条附件消息仅保留文件名。</p></body></html>", result.chats,result.messages,result.files,result.skipped)?;
        zip.start_file("index.html", options)
            .map_err(archive_error)?;
        zip.write_all(&index)?;
        zip.finish().map_err(archive_error)?;
        Ok(result)
    }
}

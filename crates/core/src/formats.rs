//! Convert a publication to bounded, deterministic text sections or image references.
//! Zip entry names never become local paths.
use anyhow::{Context, Result, bail, ensure};
use roxmltree::Document;
use std::{
    collections::HashMap,
    fs::File,
    io::{BufRead, BufReader, Read, Seek},
    path::Path,
};
use unicode_segmentation::UnicodeSegmentation;
use zip::ZipArchive;

const MAX_SOURCE: u64 = 256 << 20;
const MAX_SECTION: usize = 24 << 10;
const XML_LIMIT: u64 = 8 << 20;
pub const MAX_IMAGE: u64 = 48 << 20;
type Archive = ZipArchive<File>;

pub(crate) struct Part {
    pub label: String,
    pub text: Option<String>,
    pub entry: Option<u32>,
}

fn section(title: &str, contents: &str, add: &mut impl FnMut(Part) -> Result<()>) -> Result<()> {
    let mut from = 0;
    let mut last_line = 0;
    for (at, c) in contents.grapheme_indices(true) {
        if at - from >= MAX_SECTION {
            let end = if last_line > from + MAX_SECTION / 2 {
                last_line
            } else {
                at
            };
            add(Part {
                label: title.into(),
                text: Some(contents[from..end].into()),
                entry: None,
            })?;
            from = end;
        }
        if c == "\n" {
            last_line = at + 1;
        }
        ensure!(c.len() < MAX_SECTION, "异常文字组合过长");
    }
    if from < contents.len() {
        add(Part {
            label: title.into(),
            text: Some(contents[from..].into()),
            entry: None,
        })?;
    }
    Ok(())
}

fn txt(mut src: File, mut add: impl FnMut(Part) -> Result<()>) -> Result<()> {
    use encoding_rs::{Encoding, GB18030, UTF_8};
    ensure!(src.metadata()?.len() <= MAX_SOURCE, "文本文件过大");
    let mut sample = vec![0; 65536];
    let n = src.read(&mut sample)?;
    src.rewind()?;
    let enc = Encoding::for_bom(&sample[..n])
        .map(|p| p.0)
        .unwrap_or_else(|| {
            if std::str::from_utf8(&sample[..n]).is_err_and(|e| e.error_len().is_some()) {
                GB18030
            } else {
                UTF_8
            }
        });
    let r = encoding_rs_io::DecodeReaderBytesBuilder::new()
        .encoding(Some(enc))
        .strip_bom(true)
        .build(src);
    let mut stream = BufReader::new(r);
    let mut title = "正文".to_owned();
    let mut buf = String::new();
    let mut line = String::new();
    loop {
        line.clear();
        let n = (&mut stream).take(2 << 20).read_line(&mut line)?;
        if n == 0 {
            break;
        }
        ensure!(n < 2 << 20, "单行文字超过 2 MiB，请先分段");
        ensure!(!line.contains('\0'), "文件不像纯文本");
        let s = line.trim_end();
        if s.chars().take(90).count() < 90
            && ((s.trim_start().starts_with('第') && s.contains(['章', '节', '回', '卷']))
                || s.to_ascii_lowercase().starts_with("chapter "))
        {
            section(&title, &buf, &mut add)?;
            buf.clear();
            title = s.trim().into();
        }
        if !s.is_empty() {
            buf.push_str(s);
            buf.push('\n');
        }
        if buf.len() >= MAX_SECTION {
            section(&title, &buf, &mut add)?;
            buf.clear();
        }
    }
    section(&title, &buf, &mut add)
}

fn xml(zip: &mut Archive, name: &str) -> Result<String> {
    let mut f = zip
        .by_name(name)
        .with_context(|| format!("缺少 EPUB 资源 {name}"))?;
    ensure!(f.size() <= XML_LIMIT, "EPUB 章节过大");
    let mut s = String::new();
    (&mut f).take(XML_LIMIT + 1).read_to_string(&mut s)?;
    ensure!(s.len() as u64 <= XML_LIMIT, "EPUB 解压超限");
    if s.starts_with('\u{feff}') {
        s.remove(0);
    }
    skip_epub_doctype(&mut s)?;
    if s.contains("&nbsp;") {
        s = s.replace("&nbsp;", "\u{a0}");
    }
    Ok(s)
}

/// EPUB 3 commonly declares an empty HTML doctype. EPUB 2 also uses PUBLIC
/// identifiers. Read just the prolog, without resolving or loading any DTD.
/// The actual XML parser still rejects DTDs and unknown entity references.
fn skip_epub_doctype(xml: &mut String) -> Result<()> {
    use quick_xml::{Reader, events::Event};
    let mut reader = Reader::from_str(xml);
    loop {
        let start = reader.buffer_position() as usize;
        match reader.read_event().context("EPUB 文档头格式错误")? {
            Event::Decl(_) | Event::Comment(_) | Event::PI(_) => continue,
            Event::Text(text) if text.iter().all(u8::is_ascii_whitespace) => continue,
            Event::DocType(decl) => {
                ensure!(!decl.contains(&b'['), "EPUB 包含不支持的内部 DTD 声明");
                let end = reader.buffer_position() as usize;
                xml.replace_range(start..end, "");
                return Ok(());
            }
            _ => return Ok(()),
        }
    }
}

fn parse(s: &str) -> Result<Document<'_>> {
    Ok(Document::parse_with_options(
        s,
        roxmltree::ParsingOptions {
            nodes_limit: 200_000,
            ..Default::default()
        },
    )?)
}
fn epub(mut zip: Archive, mut add: impl FnMut(Part) -> Result<()>) -> Result<()> {
    let root = xml(&mut zip, "META-INF/container.xml")?;
    let container = parse(&root)?;
    let opf = container
        .descendants()
        .find(|n| n.has_tag_name("rootfile"))
        .and_then(|n| n.attribute("full-path"))
        .context("缺少 EPUB 书目")?;
    let pkg = xml(&mut zip, opf)?;
    let doc = parse(&pkg)?;
    let base = url::Url::parse("https://book.invalid/")?.join(opf)?;
    let items: HashMap<_, _> = doc
        .descendants()
        .filter(|n| n.has_tag_name("item"))
        .filter_map(|n| Some((n.attribute("id")?, n.attribute("href")?)))
        .collect();
    let mut total = 0;
    for (idx, node) in doc
        .descendants()
        .filter(|n| n.has_tag_name("itemref"))
        .enumerate()
    {
        let href = *items
            .get(node.attribute("idref").unwrap_or_default())
            .context("无效的 EPUB 阅读顺序")?;
        let url = base.join(href)?;
        ensure!(
            url.host_str() == Some("book.invalid"),
            "不支持外部 EPUB 资源"
        );
        let path = percent_encoding::percent_decode_str(url.path().trim_start_matches('/'))
            .decode_utf8()?;
        let content =
            xml(&mut zip, &path).with_context(|| format!("EPUB 正文第 {} 节", idx + 1))?;
        total += content.len() as u64;
        ensure!(total <= MAX_SOURCE, "EPUB 解压超限");
        let x = parse(&content).with_context(|| format!("EPUB 正文第 {} 节格式错误", idx + 1))?;
        let Some(body) = x.descendants().find(|n| n.has_tag_name("body")) else {
            continue;
        };
        let mut text = String::new();
        for n in body.descendants() {
            if n.is_element()
                && matches!(
                    n.tag_name().name(),
                    "br" | "p" | "div" | "h1" | "h2" | "h3" | "h4" | "li" | "blockquote"
                )
            {
                text.push('\n');
            } else if n.is_text()
                && !n
                    .ancestors()
                    .any(|v| matches!(v.tag_name().name(), "script" | "style" | "noscript" | "svg"))
            {
                text.push_str(n.text().unwrap_or_default());
            }
        }
        let text = text
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        let title = body
            .descendants()
            .find(|v| matches!(v.tag_name().name(), "h1" | "h2" | "h3"))
            .and_then(|v| v.text())
            .map(|s| s.trim().chars().take(96).collect())
            .unwrap_or_else(|| format!("第 {} 节", idx + 1));
        section(&title, &text, &mut add)?;
    }
    Ok(())
}

pub fn index(file: &Path, format: &str, mut add: impl FnMut(Part) -> Result<()>) -> Result<()> {
    let src = File::open(file)?;
    if format == "txt" {
        return txt(src, add);
    }
    let mut zip = ZipArchive::new(src)?;
    ensure!(zip.len() <= 20000, "压缩包条目太多");
    if format == "epub" {
        return epub(zip, add);
    }
    if !matches!(format, "cbz" | "zip") {
        bail!("仅支持 TXT、EPUB、CBZ 和图片 ZIP")
    }
    let mut pages = Vec::new();
    for i in 0..zip.len() {
        let entry = zip.by_index_raw(i)?;
        let name = entry.name()?.into_owned();
        if name
            .split('/')
            .any(|s| s.starts_with('.') || s == "__MACOSX")
        {
            continue;
        }
        let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
        if !matches!(ext.as_str(), "jpg" | "jpeg" | "webp" | "png") {
            continue;
        }
        ensure!(entry.size() <= MAX_IMAGE, "漫画单页超过 48 MiB");
        pages.push((name, i));
    }
    pages.sort_by(|a, b| alphanumeric_sort::compare_str(&a.0, &b.0));
    for (name, i) in pages {
        add(Part {
            label: name,
            text: None,
            entry: Some(i as u32),
        })?;
    }
    Ok(())
}

pub(crate) fn epub_cover(src: &Path) -> Result<Vec<u8>> {
    let mut zip = ZipArchive::new(File::open(src)?)?;
    let root = xml(&mut zip, "META-INF/container.xml")?;
    let container = parse(&root)?;
    let package = container
        .descendants()
        .find(|n| n.has_tag_name("rootfile"))
        .and_then(|n| n.attribute("full-path"))
        .context("未找到书目")?;
    let pkg = xml(&mut zip, package)?;
    let doc = parse(&pkg)?;
    let id = doc
        .descendants()
        .find(|n| n.has_tag_name("meta") && n.attribute("name") == Some("cover"))
        .and_then(|n| n.attribute("content"));
    let href = doc
        .descendants()
        .find(|n| {
            n.has_tag_name("item")
                && (n
                    .attribute("properties")
                    .unwrap_or_default()
                    .split_whitespace()
                    .any(|v| v == "cover-image")
                    || id.is_some() && id == n.attribute("id"))
        })
        .and_then(|n| n.attribute("href"))
        .context("未找到封面")?;
    let url = url::Url::parse("https://book.invalid/")?
        .join(package)?
        .join(href)?;
    ensure!(url.host_str() == Some("book.invalid"), "封面必须是本地资源");
    let name =
        percent_encoding::percent_decode_str(url.path().trim_start_matches('/')).decode_utf8()?;
    let f = zip.by_name(&name)?;
    ensure!(f.size() <= MAX_IMAGE, "封面过大");
    let mut data = vec![];
    f.take(MAX_IMAGE + 1).read_to_end(&mut data)?;
    ensure!(data.len() as u64 <= MAX_IMAGE, "封面解压超限");
    Ok(data)
}

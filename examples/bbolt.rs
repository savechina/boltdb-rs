use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::process;
use std::time::{Duration, Instant};

use boltdb::{Bucket, CheckOptions, Cursor, DB, Options};

const MAIN_USAGE: &str = "Bbolt is a tool for inspecting bbolt databases.\n\nUsage:\n\n\tbbolt command [arguments]\n\nThe commands are:\n\n    version     print the current version of bbolt\n    bench       run synthetic benchmark against bbolt\n    buckets     print a list of buckets\n    check       verifies integrity of bbolt database\n    compact     copies a bbolt database, compacting it in the process\n    dump        print a hexadecimal dump of a single page\n    get         print the value of a key in a bucket\n    info        print basic info\n    keys        print a list of keys in a bucket\n    help        print this screen\n    page        print one or more pages in human readable format\n    pages       print list of pages with their types\n    page-item   print the key and value of a page item.\n    stats       iterate over all pages and generate usage stats\n    inspect     inspect the structure of the database\n    surgery     perform surgery on bbolt database\n\nUse \"bbolt [command] -h\" for more information about a command.\n";

const USAGE_INFO: &str =
    "usage: bolt info PATH\n\nInfo prints basic information about the Bolt database at PATH.\n";
const USAGE_DUMP: &str = "usage: bolt dump PATH pageid [pageid...]\n\nDump prints a hexadecimal dump of one or more pages.\n";
const USAGE_PAGES: &str = "usage: bolt pages PATH\n\nPages prints a table of pages with their type (meta, leaf, branch, freelist).\nLeaf and branch pages will show a key count in the \"items\" column while the\nfreelist will show the number of free pages in the \"items\" column.\n\nThe \"overflow\" column shows the number of blocks that the page spills over\ninto. Normally there is no overflow but large keys and values can cause\na single page to take up multiple blocks.\n";
const USAGE_BUCKETS: &str = "usage: bolt buckets PATH\n\nPrint a list of buckets.\n";
const USAGE_STATS: &str = "usage: bolt stats PATH\n\nStats performs an extensive search of the database to track every page\nreference. It starts at the current meta page and recursively iterates\nthrough every accessible bucket.\n";

#[derive(Default)]
struct Parsed {
    values: BTreeMap<String, String>,
    bools: BTreeSet<String>,
    positional: Vec<String>,
}

fn parse_flags(
    args: &[String],
    value_flags: &[&str],
    bool_flags: &[&str],
) -> Result<Parsed, String> {
    let mut parsed = Parsed::default();
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        if arg == "--" {
            parsed.positional.extend(args[index + 1..].iter().cloned());
            break;
        }
        if !arg.starts_with('-') || arg == "-" {
            parsed.positional.push(arg.clone());
            index += 1;
            continue;
        }
        let raw = arg.trim_start_matches('-');
        let (name, inline_value) = match raw.split_once('=') {
            Some((name, value)) => (name, Some(value.to_string())),
            None => (raw, None),
        };
        let normalized = if name == "help" { "h" } else { name };
        if bool_flags.contains(&name) || normalized == "h" {
            match inline_value.as_deref() {
                Some("false") | Some("0") => {}
                _ => {
                    parsed.bools.insert(normalized.to_string());
                }
            }
            index += 1;
            continue;
        }
        if value_flags.contains(&name) {
            let value = if let Some(value) = inline_value {
                value
            } else {
                index += 1;
                args.get(index)
                    .cloned()
                    .ok_or_else(|| format!("flag needs an argument: -{name}"))?
            };
            if name == "fields" {
                if let Some(existing) = parsed.values.get_mut(name) {
                    existing.push(',');
                    existing.push_str(&value);
                } else {
                    parsed.values.insert(name.to_string(), value);
                }
            } else {
                parsed.values.insert(name.to_string(), value);
            }
            index += 1;
            continue;
        }
        return Err(format!("flag provided but not defined: -{name}"));
    }
    Ok(parsed)
}

fn usage_exit(usage: &str) -> ! {
    eprintln!("{usage}");
    process::exit(2);
}

fn main_error(message: impl std::fmt::Display) -> ! {
    println!("{message}");
    process::exit(1);
}

fn cobra_fail(message: &str, usage: &str) -> ! {
    eprintln!("Error: {message}");
    eprint!("Usage:\n{usage}\n");
    process::exit(1);
}

fn require_path(positional: &[String]) -> String {
    match positional.first() {
        Some(path) if !path.is_empty() => path.clone(),
        _ => main_error("path required"),
    }
}

fn require_existing_path(positional: &[String]) -> String {
    let path = require_path(positional);
    if !Path::new(&path).exists() {
        main_error("file not found");
    }
    path
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push_str(&format!("{byte:02x}"));
    }
    output
}

fn hex_decode(value: &str) -> Result<Vec<u8>, String> {
    if value.len() % 2 != 0 {
        return Err("encoding/hex: odd length hex string".to_string());
    }
    let mut output = Vec::with_capacity(value.len() / 2);
    for index in (0..value.len()).step_by(2) {
        let byte = u8::from_str_radix(&value[index..index + 2], 16)
            .map_err(|_| "encoding/hex: invalid byte".to_string())?;
        output.push(byte);
    }
    Ok(output)
}

fn is_printable(bytes: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    text.chars()
        .all(|character| character == ' ' || (!character.is_control() && character != '\u{fffd}'))
}

fn go_quote(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut output = String::with_capacity(bytes.len() + 2);
    output.push('"');
    let mut index = 0;
    while index < bytes.len() {
        match std::str::from_utf8(&bytes[index..]) {
            Ok(rest) => {
                for character in rest.chars() {
                    append_go_escaped_char(&mut output, character);
                }
                break;
            }
            Err(error) => {
                let valid = error.valid_up_to();
                if valid > 0 {
                    if let Ok(prefix) = std::str::from_utf8(&bytes[index..index + valid]) {
                        for character in prefix.chars() {
                            append_go_escaped_char(&mut output, character);
                        }
                    }
                    index += valid;
                } else {
                    let _ = write!(output, "\\x{:02x}", bytes[index]);
                    index += 1;
                }
            }
        }
    }
    output.push('"');
    output
}

fn append_go_escaped_char(out: &mut String, character: char) {
    use std::fmt::Write as _;
    match character {
        '"' => out.push_str("\\\""),
        '\\' => out.push_str("\\\\"),
        '\u{0007}' => out.push_str("\\a"),
        '\u{0008}' => out.push_str("\\b"),
        '\u{000c}' => out.push_str("\\f"),
        '\n' => out.push_str("\\n"),
        '\r' => out.push_str("\\r"),
        '\t' => out.push_str("\\t"),
        '\u{000b}' => out.push_str("\\v"),
        c if (c as u32) < 0x20 || c as u32 == 0x7f => {
            let _ = write!(out, "\\x{:02x}", c as u32);
        }
        c if c == ' ' || (!c.is_control() && !c.is_whitespace()) => out.push(c),
        c => {
            let code = c as u32;
            if code <= 0xffff {
                let _ = write!(out, "\\u{code:04x}");
            } else {
                let _ = write!(out, "\\U{code:08x}");
            }
        }
    }
}
fn format_bytes(bytes: &[u8], mode: &str) -> Result<Vec<u8>, String> {
    match mode {
        "ascii-encoded" => Ok(go_quote(bytes).into_bytes()),
        "hex" => Ok(hex_encode(bytes).into_bytes()),
        "bytes" => Ok(bytes.to_vec()),
        "auto" => {
            if is_printable(bytes) {
                Ok(bytes.to_vec())
            } else {
                Ok(hex_encode(bytes).into_bytes())
            }
        }
        "redacted" => Ok(format!(
            "<redacted len:{} sha256:{}>",
            bytes.len(),
            hex_encode(&sha256(bytes))
        )
        .into_bytes()),
        other => Err(format!("formatBytes: unsupported format: {other}")),
    }
}

fn write_formatted(bytes: &[u8], mode: &str) -> Result<(), String> {
    let formatted = format_bytes(bytes, mode)?;
    let mut stdout = std::io::stdout().lock();
    stdout
        .write_all(&formatted)
        .map_err(|error| error.to_string())?;
    stdout.write_all(b"\n").map_err(|error| error.to_string())
}

fn read_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    bytes
        .get(offset..offset + 2)?
        .try_into()
        .ok()
        .map(u16::from_le_bytes)
}

fn read_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    bytes
        .get(offset..offset + 4)?
        .try_into()
        .ok()
        .map(u32::from_le_bytes)
}

fn read_u64(bytes: &[u8], offset: usize) -> Option<u64> {
    bytes
        .get(offset..offset + 8)?
        .try_into()
        .ok()
        .map(u64::from_le_bytes)
}

fn read_meta_head(path: &str) -> Result<(usize, u64), String> {
    let mut file = File::open(path).map_err(|error| error.to_string())?;
    let mut buffer = vec![0u8; 4096];
    file.read_exact(&mut buffer)
        .map_err(|error| error.to_string())?;
    let magic = read_u32(&buffer, 16).ok_or("short meta page")?;
    if magic != 0xed0cdaed {
        return Err("the Meta Page has wrong (unexpected) magic".to_string());
    }
    let page_size = read_u32(&buffer, 24).ok_or("short meta page")? as usize;
    let hwm = read_u64(&buffer, 56).ok_or("short meta page")?;
    if page_size == 0 {
        return Err("invalid page size".to_string());
    }
    Ok((page_size, hwm))
}

#[derive(Clone, Copy)]
struct RawPageHeader {
    id: u64,
    flags: u16,
    count: u16,
    overflow: u32,
}

fn parse_raw_header(buffer: &[u8]) -> Option<RawPageHeader> {
    Some(RawPageHeader {
        id: read_u64(buffer, 0)?,
        flags: read_u16(buffer, 8)?,
        count: read_u16(buffer, 10)?,
        overflow: read_u32(buffer, 12)?,
    })
}

fn raw_page_type(flags: u16) -> String {
    match flags {
        0x01 => "branch".to_string(),
        0x02 => "leaf".to_string(),
        0x04 => "meta".to_string(),
        0x10 => "freelist".to_string(),
        other => format!("unknown<{other:02x}>"),
    }
}

fn read_raw_page(path: &str, page_id: u64) -> Result<(usize, Vec<u8>, RawPageHeader), String> {
    let (page_size, hwm) = read_meta_head(path)?;
    let offset = page_id
        .checked_mul(page_size as u64)
        .ok_or("page offset overflow")?;
    let mut file = File::open(path).map_err(|error| error.to_string())?;
    let mut buffer = vec![0u8; page_size];
    file.seek(SeekFrom::Start(offset))
        .map_err(|error| error.to_string())?;
    file.read_exact(&mut buffer)
        .map_err(|error| error.to_string())?;
    let header = parse_raw_header(&buffer).ok_or_else(|| "error: invalid value".to_string())?;
    if header.id != page_id {
        return Err(format!(
            "error: invalid value due to unexpected Page id: {} != {page_id}",
            header.id
        ));
    }
    if header.overflow as u64 >= hwm.saturating_sub(3) {
        return Err(format!(
            "error: invalid value, Page claims to have {} overflow pages (>=hwm={hwm}). Interrupting to avoid risky OOM",
            header.overflow
        ));
    }
    if header.overflow == 0 {
        return Ok((page_size, buffer, header));
    }
    let length = (header.overflow as usize + 1)
        .checked_mul(page_size)
        .ok_or("page size overflow")?;
    let mut full = vec![0u8; length];
    file.seek(SeekFrom::Start(offset))
        .map_err(|error| error.to_string())?;
    file.read_exact(&mut full)
        .map_err(|error| error.to_string())?;
    let header = parse_raw_header(&full).ok_or_else(|| "error: invalid value".to_string())?;
    if header.id != page_id {
        return Err(format!(
            "error: invalid value due to unexpected Page id: {} != {page_id}",
            header.id
        ));
    }
    Ok((page_size, full, header))
}

fn dump_page_bytes(path: &str, page_id: u64) -> Result<String, String> {
    let (page_size, _) = read_meta_head(path)?;
    let mut file = File::open(path).map_err(|error| error.to_string())?;
    let mut buffer = vec![0u8; page_size];
    file.seek(SeekFrom::Start(page_id * page_size as u64))
        .map_err(|error| error.to_string())?;
    file.read_exact(&mut buffer)
        .map_err(|error| error.to_string())?;
    let addr = page_id * page_size as u64;
    let mut output = String::new();
    let mut previous: Option<&[u8]> = None;
    let mut skipped = false;
    let mut offset = 0usize;
    while offset < page_size {
        let line = &buffer[offset..offset + 16];
        let last = offset == page_size - 16;
        if previous == Some(line) && !last {
            if !skipped {
                output.push_str(&format!("{:07x} *\n", addr + offset as u64));
                skipped = true;
            }
        } else {
            output.push_str(&format!("{:07x} ", addr + offset as u64));
            for pair in line.chunks_exact(2) {
                output.push_str(&format!("{:02x}{:02x} ", pair[0], pair[1]));
            }
            output.pop();
            output.push('\n');
            skipped = false;
        }
        previous = Some(line);
        offset += 16;
    }
    output.push('\n');
    Ok(output)
}

fn command_dump(args: &[String]) {
    let parsed = match parse_flags(args, &[], &["h"]) {
        Ok(parsed) => parsed,
        Err(error) => main_error(error),
    };
    if parsed.bools.contains("h") {
        usage_exit(USAGE_DUMP);
    }
    let path = require_existing_path(&parsed.positional);
    let page_ids: Vec<String> = parsed.positional[1..].to_vec();
    if page_ids.is_empty() {
        main_error("page id required");
    }
    for (index, raw_id) in page_ids.iter().enumerate() {
        let page_id = match raw_id.parse::<u64>() {
            Ok(page_id) => page_id,
            Err(_) => main_error(format!(
                "strconv.ParseUint: parsing \"{raw_id}\": invalid syntax"
            )),
        };
        if index > 0 {
            println!("===============================================");
        }
        match dump_page_bytes(&path, page_id) {
            Ok(text) => print!("{text}"),
            Err(error) => main_error(error),
        }
    }
}

fn command_page(args: &[String]) {
    let parsed = match parse_flags(args, &["format-value"], &["h", "all"]) {
        Ok(parsed) => parsed,
        Err(error) => main_error(error),
    };
    if parsed.bools.contains("h") {
        usage_exit(
            "usage: bolt page PATH pageid [pageid...]\n   or: bolt page --all PATH\n\nAdditional options include:\n\n\t--all\n\t\tprints all pages (only skips pages that were considered successful overflow pages) \n\t--format-value=auto|ascii-encoded|hex|bytes|redacted (default: auto)\n\t\tprints values (on the leaf page) using the given format.\n\nPage prints one or more pages in human readable format.\n",
        );
    }
    let path = require_existing_path(&parsed.positional);
    let format = parsed
        .values
        .get("format-value")
        .map(String::as_str)
        .unwrap_or("auto");
    let page_ids: Vec<u64> = if parsed.bools.contains("all") {
        let (page_size, hwm) = match read_meta_head(&path) {
            Ok(value) => value,
            Err(error) => main_error(error),
        };
        let mut ids = Vec::new();
        let mut page_id = 0u64;
        while page_id < hwm {
            ids.push(page_id);
            match read_raw_page(&path, page_id) {
                Ok((_, _, header)) => {
                    let _ = page_size;
                    page_id += header.overflow as u64 + 1;
                }
                Err(_) => page_id += 1,
            }
        }
        ids
    } else {
        let raw_ids = &parsed.positional[1..];
        if raw_ids.is_empty() {
            main_error("page id required");
        }
        raw_ids
            .iter()
            .map(|raw| match raw.parse::<u64>() {
                Ok(id) => id,
                Err(_) => main_error(format!(
                    "strconv.ParseUint: parsing \"{raw}\": invalid syntax"
                )),
            })
            .collect()
    };
    for (index, page_id) in page_ids.iter().enumerate() {
        if index > 0 {
            println!("===============================================");
        }
        match print_human_page(&path, *page_id, format) {
            Ok(()) => {}
            Err(error) => {
                println!("Prining page {page_id} failed: {error}. Continuing...");
            }
        }
    }
}

fn print_human_page(path: &str, page_id: u64, format: &str) -> Result<(), String> {
    let (_page_size, buffer, header) = read_raw_page(path, page_id)?;
    println!("Page ID:    {}", header.id);
    println!("Page Type:  {}", raw_page_type(header.flags));
    println!("Total Size: {} bytes", buffer.len());
    println!("Overflow pages: {}", header.overflow);
    match header.flags {
        0x04 => print_meta_page(&buffer)?,
        0x02 => print_leaf_page(&buffer, header.count, format)?,
        0x01 => print_branch_page(&buffer, header.count)?,
        0x10 => print_freelist_page(&buffer, header.count)?,
        _ => {}
    }
    Ok(())
}

fn print_meta_page(buffer: &[u8]) -> Result<(), String> {
    let version = read_u32(buffer, 20).ok_or("short meta page")?;
    let page_size = read_u32(buffer, 24).ok_or("short meta page")?;
    let flags = read_u32(buffer, 28).ok_or("short meta page")?;
    let root = read_u64(buffer, 32).ok_or("short meta page")?;
    let freelist = read_u64(buffer, 48).ok_or("short meta page")?;
    let pgid = read_u64(buffer, 56).ok_or("short meta page")?;
    let txid = read_u64(buffer, 64).ok_or("short meta page")?;
    let checksum = read_u64(buffer, 72).ok_or("short meta page")?;
    println!("Version:    {version}");
    println!("Page Size:  {page_size} bytes");
    println!("Flags:      {flags:08x}");
    println!("Root:       <pgid={root}>");
    println!("Freelist:   <pgid={freelist}>");
    println!("HWM:        <pgid={pgid}>");
    println!("Txn ID:     {txid}");
    println!("Checksum:   {checksum:016x}");
    println!();
    Ok(())
}

fn print_leaf_page(buffer: &[u8], count: u16, format: &str) -> Result<(), String> {
    println!("Item Count: {count}");
    println!();
    for index in 0..count as usize {
        let base = 16 + index * 16;
        let flags = read_u32(buffer, base).ok_or("short leaf page")?;
        let pos = read_u32(buffer, base + 4).ok_or("short leaf page")? as usize;
        let key_size = read_u32(buffer, base + 8).ok_or("short leaf page")? as usize;
        let value_size = read_u32(buffer, base + 12).ok_or("short leaf page")? as usize;
        let key_start = base
            .checked_add(pos)
            .ok_or("invalid leaf element position")?;
        let key_end = key_start
            .checked_add(key_size)
            .ok_or("invalid leaf key size")?;
        let value_end = key_end
            .checked_add(value_size)
            .ok_or("invalid leaf value size")?;
        let key = buffer
            .get(key_start..key_end)
            .ok_or("invalid leaf padding")?;
        let value = buffer
            .get(key_end..value_end)
            .ok_or("invalid leaf padding")?;
        let key_text = if is_printable(key) {
            go_quote(key)
        } else {
            hex_encode(key)
        };
        let value_text = if flags & 1 != 0 {
            let root = read_u64(value, 0).ok_or("short bucket value")?;
            let sequence = read_u64(value, 8).ok_or("short bucket value")?;
            format!("<pgid={root},seq={sequence}>")
        } else {
            String::from_utf8_lossy(&format_bytes(value, format)?).into_owned()
        };
        println!("{key_text}: {value_text}");
    }
    println!();
    Ok(())
}

fn print_branch_page(buffer: &[u8], count: u16) -> Result<(), String> {
    println!("Item Count: {count}");
    println!();
    for index in 0..count as usize {
        let base = 16 + index * 16;
        let pos = read_u32(buffer, base).ok_or("short branch page")? as usize;
        let key_size = read_u32(buffer, base + 4).ok_or("short branch page")? as usize;
        let pgid = read_u64(buffer, base + 8).ok_or("short branch page")?;
        let key_start = base
            .checked_add(pos)
            .ok_or("invalid branch element position")?;
        let key_end = key_start
            .checked_add(key_size)
            .ok_or("invalid branch key size")?;
        let key = buffer
            .get(key_start..key_end)
            .ok_or("invalid branch padding")?;
        let key_text = if is_printable(key) {
            go_quote(key)
        } else {
            hex_encode(key)
        };
        println!("{key_text}: <pgid={pgid}>");
    }
    println!();
    Ok(())
}

fn print_freelist_page(buffer: &[u8], header_count: u16) -> Result<(), String> {
    let (count, start) = if header_count == u16::MAX {
        let count = read_u64(buffer, 16).ok_or("short freelist page")?;
        (count, 24)
    } else {
        (header_count as u64, 16)
    };
    println!("Item Count: {count}");
    println!(
        "Overflow: {}",
        read_u32(buffer, 12).ok_or("short freelist page")?
    );
    println!();
    for index in 0..count as usize {
        let id = read_u64(buffer, start + index * 8).ok_or("short freelist page")?;
        println!("{id}");
    }
    println!();
    Ok(())
}

fn command_page_item(args: &[String]) {
    let parsed = match parse_flags(args, &["format"], &["h", "key-only", "value-only"]) {
        Ok(parsed) => parsed,
        Err(error) => main_error(error),
    };
    if parsed.bools.contains("h") {
        usage_exit(
            "usage: bolt page-item [options] PATH pageid itemid\n\nAdditional options include:\n\n\t--key-only\n\t\tPrint only the key\n\t--value-only\n\t\tPrint only the value\n\t--format\n\t\tOutput format. One of: auto|ascii-encoded|hex|bytes|redacted (default=auto)\n\npage-item prints a page item key and value.\n",
        );
    }
    if parsed.bools.contains("key-only") && parsed.bools.contains("value-only") {
        main_error("The --key-only or --value-only flag may be set, but not both.");
    }
    let path = require_existing_path(&parsed.positional);
    let page_id = parsed
        .positional
        .get(1)
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or_else(|| main_error("invalid page id"));
    let item_id = parsed
        .positional
        .get(2)
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or_else(|| main_error("invalid item id"));
    let format = parsed
        .values
        .get("format")
        .map(String::as_str)
        .unwrap_or("auto");
    let (_, buffer, header) = match read_raw_page(&path, page_id) {
        Ok(value) => value,
        Err(error) => main_error(error),
    };
    if header.flags != 0x02 {
        main_error(format!(
            "leafPageElement: expected page type of 'leaf', but got '{}'",
            raw_page_type(header.flags)
        ));
    }
    if item_id >= header.count as u64 {
        main_error(format!(
            "leafPageElement: expected item index less than {}, but got {item_id}",
            header.count
        ));
    }
    let base = 16 + item_id as usize * 16;
    let pos = read_u32(&buffer, base + 4).unwrap_or(0) as usize;
    let key_size = read_u32(&buffer, base + 8).unwrap_or(0) as usize;
    let value_size = read_u32(&buffer, base + 12).unwrap_or(0) as usize;
    let key = &buffer[base + pos..base + pos + key_size];
    let value = &buffer[base + pos + key_size..base + pos + key_size + value_size];
    if !parsed.bools.contains("value-only") {
        if let Err(error) = write_formatted(key, format) {
            main_error(error);
        }
    }
    if !parsed.bools.contains("key-only") {
        if let Err(error) = write_formatted(value, format) {
            main_error(error);
        }
    }
}

fn command_info(args: &[String]) {
    let parsed = match parse_flags(args, &[], &["h"]) {
        Ok(parsed) => parsed,
        Err(error) => main_error(error),
    };
    if parsed.bools.contains("h") {
        usage_exit(USAGE_INFO);
    }
    let path = require_existing_path(&parsed.positional);
    let db = match DB::open_with(&path, Options::default().read_only(true)) {
        Ok(db) => db,
        Err(error) => main_error(error),
    };
    println!("Page Size: {}", db.info().page_size);
    let _ = db.close();
}

fn command_stats(args: &[String]) {
    let parsed = match parse_flags(args, &[], &["h"]) {
        Ok(parsed) => parsed,
        Err(error) => main_error(error),
    };
    if parsed.bools.contains("h") {
        usage_exit(USAGE_STATS);
    }
    let path = require_existing_path(&parsed.positional);
    let prefix = parsed.positional.get(1).cloned().unwrap_or_default();
    let db = match DB::open_with(&path, Options::default().read_only(true)) {
        Ok(db) => db,
        Err(error) => main_error(error),
    };
    let result = db.view(|tx| {
        let mut stats = boltdb::BucketStats::default();
        let mut count = 0usize;
        tx.for_each(|name, bucket| {
            if name.starts_with(prefix.as_bytes()) {
                stats.add(bucket.stats());
                count += 1;
            }
            Ok(())
        })?;
        println!("Aggregate statistics for {count} buckets\n");
        println!("Page count statistics");
        println!("\tNumber of logical branch pages: {}", stats.branch_page_n);
        println!(
            "\tNumber of physical branch overflow pages: {}",
            stats.branch_overflow_n
        );
        println!("\tNumber of logical leaf pages: {}", stats.leaf_page_n);
        println!(
            "\tNumber of physical leaf overflow pages: {}",
            stats.leaf_overflow_n
        );
        println!("Tree statistics");
        println!("\tNumber of keys/value pairs: {}", stats.key_n);
        println!("\tNumber of levels in B+tree: {}", stats.depth);
        println!("Page size utilization");
        println!(
            "\tBytes allocated for physical branch pages: {}",
            stats.branch_alloc
        );
        let branch_pct = if stats.branch_alloc != 0 {
            (stats.branch_inuse as f32 * 100.0 / stats.branch_alloc as f32) as i64
        } else {
            0
        };
        println!(
            "\tBytes actually used for branch data: {} ({branch_pct}%)",
            stats.branch_inuse
        );
        println!(
            "\tBytes allocated for physical leaf pages: {}",
            stats.leaf_alloc
        );
        let leaf_pct = if stats.leaf_alloc != 0 {
            (stats.leaf_inuse as f32 * 100.0 / stats.leaf_alloc as f32) as i64
        } else {
            0
        };
        println!(
            "\tBytes actually used for leaf data: {} ({leaf_pct}%)",
            stats.leaf_inuse
        );
        println!("Bucket statistics");
        println!("\tTotal number of buckets: {}", stats.bucket_n);
        let bucket_pct = if stats.bucket_n != 0 {
            (stats.inline_bucket_n as f32 * 100.0 / stats.bucket_n as f32) as i64
        } else {
            0
        };
        println!(
            "\tTotal number on inlined buckets: {} ({bucket_pct}%)",
            stats.inline_bucket_n
        );
        let inline_pct = if stats.leaf_inuse != 0 {
            (stats.inline_bucket_inuse as f32 * 100.0 / stats.leaf_inuse as f32) as i64
        } else {
            0
        };
        println!(
            "\tBytes used for inlined buckets: {} ({inline_pct}%)",
            stats.inline_bucket_inuse
        );
        Ok(())
    });
    let _ = db.close();
    if let Err(error) = result {
        main_error(error);
    }
}

fn find_bucket<'tx>(
    tx: &boltdb::Tx<'tx>,
    names: &[String],
) -> Result<boltdb::Bucket<'tx>, boltdb::Error> {
    let first = names.first().ok_or(boltdb::Error::BucketNotFound)?;
    let mut bucket = tx
        .bucket(first.as_bytes())
        .ok_or(boltdb::Error::BucketNotFound)?;
    for name in &names[1..] {
        bucket = bucket
            .bucket(name.as_bytes())
            .ok_or(boltdb::Error::BucketNotFound)?;
    }
    Ok(bucket)
}

fn command_buckets(args: &[String]) {
    let parsed = match parse_flags(args, &[], &["h"]) {
        Ok(parsed) => parsed,
        Err(error) => main_error(error),
    };
    if parsed.bools.contains("h") {
        usage_exit(USAGE_BUCKETS);
    }
    let path = require_existing_path(&parsed.positional);
    let db = match DB::open_with(&path, Options::default().read_only(true)) {
        Ok(db) => db,
        Err(error) => main_error(error),
    };
    let result = db.view(|tx| {
        tx.for_each(|name, _bucket| {
            println!("{}", String::from_utf8_lossy(name));
            Ok(())
        })
    });
    let _ = db.close();
    if let Err(error) = result {
        main_error(error);
    }
}

fn command_keys(args: &[String]) {
    let parsed = match parse_flags(args, &["format"], &["h"]) {
        Ok(parsed) => parsed,
        Err(error) => main_error(error),
    };
    if parsed.bools.contains("h") {
        usage_exit(
            "usage: bolt keys PATH [BUCKET...]\n\nPrint a list of keys in the given (sub)bucket.\n=======\n\nAdditional options include:\n\n\t--format\n\t\tOutput format. One of: auto|ascii-encoded|hex|bytes|redacted (default=auto)\n\nPrint a list of keys in the given bucket.\n",
        );
    }
    if parsed.positional.len() < 2 {
        main_error("not enough arguments");
    }
    let path = require_existing_path(&parsed.positional);
    let buckets = &parsed.positional[1..];
    let format = parsed
        .values
        .get("format")
        .map(String::as_str)
        .unwrap_or("auto");
    let db = match DB::open_with(&path, Options::default().read_only(true)) {
        Ok(db) => db,
        Err(error) => main_error(error),
    };
    let result = db.view(|tx| {
        let bucket = find_bucket(tx, buckets)?;
        bucket.for_each(|key, _value| {
            write_formatted(key, format)
                .map_err(|error| boltdb::Error::Io(std::io::Error::other(error)))?;
            Ok(())
        })
    });
    let _ = db.close();
    if let Err(error) = result {
        main_error(error);
    }
}

fn command_get(args: &[String]) {
    let parsed = match parse_flags(args, &["format", "parse-format"], &["h"]) {
        Ok(parsed) => parsed,
        Err(error) => main_error(error),
    };
    if parsed.bools.contains("h") {
        usage_exit(
            "usage: bolt get PATH [BUCKET..] KEY\n\nPrint the value of the given key in the given (sub)bucket.\n\nAdditional options include:\n\n\t--format\n\t\tOutput format. One of: auto|ascii-encoded|hex|bytes|redacted (default: auto)\n\t--parse-format\n\t\tInput format (of key). One of: ascii-encoded|hex (default=ascii-encoded)\"\n",
        );
    }
    if parsed.positional.len() < 3 {
        main_error("not enough arguments");
    }
    let path = require_existing_path(&parsed.positional);
    let buckets = &parsed.positional[1..parsed.positional.len() - 1];
    let raw_key = parsed.positional.last().cloned().unwrap_or_default();
    let parse_format = parsed
        .values
        .get("parse-format")
        .map(String::as_str)
        .unwrap_or("ascii-encoded");
    let key = match parse_format {
        "ascii-encoded" => raw_key.into_bytes(),
        "hex" => match hex_decode(&raw_key) {
            Ok(bytes) => bytes,
            Err(error) => main_error(error),
        },
        other => main_error(format!("parseBytes: unsupported format: {other}")),
    };
    if key.is_empty() {
        main_error("key required");
    }
    let format = parsed
        .values
        .get("format")
        .map(String::as_str)
        .unwrap_or("auto");
    let db = match DB::open_with(&path, Options::default().read_only(true)) {
        Ok(db) => db,
        Err(error) => main_error(error),
    };
    let result = db.view(|tx| {
        let bucket = find_bucket(tx, buckets)?;
        let value = bucket.get(&key).ok_or_else(|| {
            let quoted = go_quote(&key);
            let hex = hex_encode(&key);
            boltdb::Error::Io(std::io::Error::other(format!(
                "Error key not found for key: {quoted} hex: \"{hex}\""
            )))
        })?;
        write_formatted(value, format)
            .map_err(|error| boltdb::Error::Io(std::io::Error::other(error)))?;
        Ok(())
    });
    let _ = db.close();
    if let Err(error) = result {
        main_error(error);
    }
}

fn command_pages(args: &[String]) {
    let parsed = match parse_flags(args, &[], &["h"]) {
        Ok(parsed) => parsed,
        Err(error) => main_error(error),
    };
    if parsed.bools.contains("h") {
        usage_exit(USAGE_PAGES);
    }
    let path = require_existing_path(&parsed.positional);
    let db = match DB::open_with(
        &path,
        Options::default().read_only(true).pre_load_freelist(true),
    ) {
        Ok(db) => db,
        Err(error) => main_error(error),
    };
    let result = db.view(|tx| {
        println!("ID       TYPE       ITEMS  OVRFLW");
        println!("======== ========== ====== ======");
        let mut id = 0u64;
        loop {
            let page = match tx.page(id) {
                Ok(Some(page)) => page,
                Ok(None) => break,
                Err(error) => return Err(error),
            };
            let mut count = String::new();
            let mut overflow = String::new();
            if page.r#type != "free" {
                count = page.count.to_string();
                if page.overflow_count > 0 {
                    overflow = page.overflow_count.to_string();
                }
            }
            println!(
                "{:<8} {:<10} {:<6} {:<6}",
                page.id, page.r#type, count, overflow
            );
            id += 1;
            if page.r#type != "free" {
                id += page.overflow_count as u64;
            }
        }
        Ok(())
    });
    let _ = db.close();
    if let Err(error) = result {
        main_error(error);
    }
}

fn bench_key_source(size: usize, random: bool) -> impl FnMut() -> Vec<u8> {
    use std::hash::{BuildHasher, RandomState};
    let seed = RandomState::new();
    let mut index = 0u32;
    move || {
        index = index.wrapping_add(1);
        let number = if random {
            seed.hash_one(index) as u32
        } else {
            index
        };
        let mut key = vec![0; size];
        key[..4].copy_from_slice(&number.to_be_bytes());
        key
    }
}

fn command_bench(args: &[String]) {
    let value_flags = [
        "profile-mode",
        "write-mode",
        "read-mode",
        "count",
        "batch-size",
        "key-size",
        "value-size",
        "cpuprofile",
        "memprofile",
        "blockprofile",
        "fill-percent",
        "path",
    ];
    let parsed = match parse_flags(
        args,
        &value_flags,
        &["h", "no-sync", "work", "gobench-output"],
    ) {
        Ok(parsed) => parsed,
        Err(error) => main_error(error),
    };
    if parsed.bools.contains("h") {
        usage_exit("usage: bolt bench [options]\n");
    }
    let iterations: i64 = parsed
        .values
        .get("count")
        .and_then(|value| value.parse().ok())
        .unwrap_or(1000);
    let mut batch_size: i64 = parsed
        .values
        .get("batch-size")
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    if batch_size == 0 {
        batch_size = iterations;
    } else if iterations % batch_size != 0 {
        main_error("number of iterations must be divisible by the batch size");
    }
    let key_size: usize = parsed
        .values
        .get("key-size")
        .and_then(|value| value.parse().ok())
        .unwrap_or(8);
    let value_size: usize = parsed
        .values
        .get("value-size")
        .and_then(|value| value.parse().ok())
        .unwrap_or(32);
    let write_mode = parsed
        .values
        .get("write-mode")
        .map(String::as_str)
        .unwrap_or("seq");
    if !matches!(write_mode, "seq" | "rnd" | "seq-nest" | "rnd-nest") {
        main_error(format!("write: invalid write mode: {write_mode}"));
    }
    if iterations <= 0 || batch_size <= 0 || key_size < 4 {
        main_error("bench requires a positive count and batch size and at least four key bytes");
    }
    let random_read = match parsed
        .values
        .get("read-mode")
        .map(String::as_str)
        .unwrap_or("seq")
    {
        "seq" => false,
        "rnd" => true,
        other => main_error(format!("bench: read: invalid read mode: {other}")),
    };
    for name in ["profile-mode", "cpuprofile", "memprofile", "blockprofile"] {
        if parsed.values.contains_key(name) {
            main_error(format!(
                "Go runtime profiling is unavailable in Rust: -{name}"
            ));
        }
    }
    let fill = parsed
        .values
        .get("fill-percent")
        .map_or(boltdb::DEFAULT_FILL_PERCENT, |v| {
            v.parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())
                .unwrap_or_else(|| main_error("invalid fill-percent"))
        });
    let nested = write_mode.ends_with("-nest");
    let mut next_key = bench_key_source(key_size, write_mode.starts_with("rnd"));
    let work = parsed.bools.contains("work");
    let path = parsed.values.get("path").map(std::path::PathBuf::from);
    let mut builder = tempfile::Builder::new();
    builder.prefix("bolt-bench-");
    let file = if let Some(path) = &path {
        // Reserve without truncating an existing database.
        File::create_new(path).unwrap_or_else(|e| main_error(e));
        path.clone()
    } else {
        let (_, path) = builder
            .tempfile()
            .and_then(|tmp| tmp.keep().map_err(|e| e.error))
            .unwrap_or_else(|e| main_error(e));
        path
    };
    if work {
        eprintln!("work: {}", file.display());
    }
    let no_sync = parsed.bools.contains("no-sync");
    let db =
        DB::open_with(&file, Options::default().no_sync(no_sync)).unwrap_or_else(|e| main_error(e));
    eprintln!("starting write benchmark.");
    let write_start = Instant::now();
    let mut write_ops = 0u64;
    let mut keys = Vec::new();
    let value = vec![0; value_size];
    for iteration in (0..iterations).step_by(batch_size as usize) {
        eprintln!("Starting write iteration {iteration}");
        db.update(|tx| {
            let top = tx.create_bucket_if_not_exists(b"bench")?;
            top.set_fill_percent(fill);
            let name = nested.then(&mut next_key);
            let bucket = if let Some(name) = &name {
                top.create_bucket_if_not_exists(name)?
            } else {
                top
            };
            bucket.set_fill_percent(fill);
            for _ in 0..batch_size {
                let key = next_key();
                bucket.put(&key, &value)?;
                if random_read {
                    keys.push((name.clone(), key));
                }
                write_ops += 1;
            }
            Ok(())
        })
        .unwrap_or_else(|e| main_error(format!("write: {e}")));
        eprintln!("Finished write iteration {iteration}");
    }
    let write_elapsed = write_start.elapsed();
    eprintln!("starting read benchmark.");
    let read_start = Instant::now();
    let mut read_ops = 0u64;
    db.view(|tx| {
        let top = tx.bucket(b"bench").ok_or(boltdb::Error::BucketNotFound)?;
        loop {
            let before = read_ops;
            if random_read {
                for (name, key) in &keys {
                    let child = name
                        .as_ref()
                        .map(|name| top.bucket(name).ok_or(boltdb::Error::BucketNotFound))
                        .transpose()?;
                    child
                        .as_ref()
                        .unwrap_or(&top)
                        .get(key)
                        .ok_or(boltdb::Error::Invalid)?;
                    read_ops += 1;
                }
            } else {
                let mut scan = |bucket: &Bucket<'_>| {
                    bucket.for_each(|_, value| {
                        value.ok_or(boltdb::Error::Invalid)?;
                        read_ops += 1;
                        Ok(())
                    })
                };
                if nested {
                    top.for_each_bucket(|_, child| scan(child))?;
                } else {
                    scan(&top)?;
                }
            }
            if write_mode.starts_with("seq") && read_ops - before != write_ops {
                return Err(boltdb::Error::Invalid);
            }
            if read_start.elapsed() >= Duration::from_secs(1) {
                break;
            }
        }
        Ok(())
    })
    .unwrap_or_else(|e| main_error(format!("bench: read: {e}")));
    let read_elapsed = read_start.elapsed();
    let _ = db.close();
    if !work {
        let _ = fs::remove_file(file);
    }
    if parsed.bools.contains("gobench-output") {
        print_go_bench("BenchmarkWrite", write_ops, write_elapsed);
        print_go_bench("BenchmarkRead", read_ops, read_elapsed);
    } else {
        print_bench_line("# Write", write_ops, write_elapsed);
        print_bench_line("# Read", read_ops, read_elapsed);
    }
    eprintln!();
}

fn format_go_duration(duration: Duration) -> String {
    let ns = duration.as_nanos();
    if ns < 1_000 {
        format!("{ns}ns")
    } else if ns < 1_000_000 {
        format!("{:.3}µs", ns as f64 / 1_000.0)
    } else if ns < 1_000_000_000 {
        format!("{:.6}ms", ns as f64 / 1_000_000.0)
    } else {
        format!("{:.6}s", ns as f64 / 1_000_000_000.0)
    }
}

fn print_go_bench(name: &str, ops: u64, duration: Duration) {
    let per_op = if ops > 0 {
        duration.as_nanos() as f64 / ops as f64
    } else {
        0.0
    };
    println!("{name}\t{ops}\t{:.2} ns/op", per_op);
}

fn print_bench_line(label: &str, ops: u64, duration: Duration) {
    let duration_text = format_go_duration(duration);
    let per_op = if ops > 0 {
        format_go_duration(duration / ops as u32)
    } else {
        "0s".to_string()
    };
    let per_second = if duration.as_secs_f64() > 0.0 {
        (ops as f64 / duration.as_secs_f64()) as u64
    } else {
        0
    };
    println!("{label}\t{ops}(ops)\t{duration_text}\t({per_op}/op)\t({per_second} op/sec)");
}

fn command_compact(args: &[String]) {
    let parsed = match parse_flags(args, &["o", "tx-max-size"], &["h", "no-sync"]) {
        Ok(parsed) => parsed,
        Err(error) => main_error(error),
    };
    let dst_path = parsed.values.get("o").cloned().unwrap_or_default();
    if dst_path.is_empty() {
        main_error("output file required");
    }
    let src_path = require_path(&parsed.positional);
    let initial_size = match fs::metadata(&src_path) {
        Ok(metadata) => metadata.len(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => main_error("file not found"),
        Err(error) => main_error(error),
    };
    let tx_max_size: u64 = parsed
        .values
        .get("tx-max-size")
        .and_then(|value| value.parse().ok())
        .unwrap_or(65536);
    let src = match DB::open_with(&src_path, Options::default().read_only(true)) {
        Ok(db) => db,
        Err(error) => main_error(error),
    };
    let dst_options = Options::default().no_sync(parsed.bools.contains("no-sync"));
    let dst = match DB::open_with(&dst_path, dst_options) {
        Ok(db) => db,
        Err(error) => main_error(error),
    };
    if let Err(error) = boltdb::compact(&dst, &src, tx_max_size) {
        main_error(error);
    }
    let _ = dst.close();
    let _ = src.close();
    let final_size = match fs::metadata(&dst_path) {
        Ok(metadata) => metadata.len(),
        Err(error) => main_error(error),
    };
    if final_size == 0 {
        main_error("zero db size");
    }
    println!(
        "{initial_size} -> {final_size} bytes (gain={:.2}x)",
        initial_size as f64 / final_size as f64
    );
}

/// The reference `Tx.Inspect` shape with the raw bucket-name bytes, so the
/// JSON encoder renders non-UTF-8 names exactly like Go's `encoding/json`
/// (a `String` would already have lost the distinction between an invalid byte
/// and a genuine U+FFFD character).
struct RawStructure {
    name: Vec<u8>,
    key_n: i64,
    children: Vec<RawStructure>,
}

/// Build the structure the reference CLI prints: the inspected bucket is named
/// `name`, `key_n` counts non-bucket entries, and child buckets appear in key
/// order under their raw key.
fn inspect_walk<'a>(
    cursor: &Cursor<'a>,
    child: &dyn Fn(&[u8]) -> Option<Bucket<'a>>,
    name: &[u8],
) -> RawStructure {
    let mut structure = RawStructure {
        name: name.to_vec(),
        key_n: 0,
        children: Vec::new(),
    };
    let mut entry = cursor.first();
    while let Some(item) = entry {
        let key = item.key();
        if let Some(bucket) = child(key) {
            let child_cursor = bucket.cursor();
            let lookup = |k: &[u8]| bucket.bucket(k);
            structure
                .children
                .push(inspect_walk(&child_cursor, &lookup, key));
        } else {
            structure.key_n += 1;
        }
        entry = cursor.next();
    }
    structure
}

/// Encode a reference `string` built from raw `bytes` as a JSON string the way
/// the reference CLI's `json.MarshalIndent` does: the JSON escapes (with `\b`
/// and `\f` for the two remaining shorthand control characters), Go's
/// HTML-safe escapes for `<`, `>`, and `&`, the U+2028/U+2029 escapes, and
/// the `\ufffd` escape for every invalid byte (a genuine U+FFFD character
/// stays raw, exactly like `encoding/json`).
fn json_escape(bytes: &[u8]) -> String {
    let mut output = String::new();
    output.push('"');
    let mut rest = bytes;
    loop {
        match std::str::from_utf8(rest) {
            Ok(valid) => {
                escape_json_text(valid, &mut output);
                break;
            }
            Err(error) => {
                let valid_up_to = error.valid_up_to();
                let invalid_len = error.error_len().unwrap_or(rest.len() - valid_up_to);
                // INVARIANT(indexing): `valid_up_to` is the length of the valid
                // UTF-8 prefix `from_utf8` just reported, so it is <= rest.len().
                let valid = &rest[..valid_up_to];
                // The prefix is valid UTF-8 by construction, so the lossy
                // conversion is exact and needs no fallible unwrap.
                escape_json_text(&String::from_utf8_lossy(valid), &mut output);
                for _ in 0..invalid_len {
                    output.push_str("\\ufffd");
                }
                // INVARIANT(indexing): `error_len` is `Some(n)` only for a
                // complete invalid sequence inside `rest` and `None` for the
                // whole tail, so `valid_up_to + invalid_len` is <= rest.len().
                rest = &rest[valid_up_to + invalid_len..];
            }
        }
    }
    output.push('"');
    output
}

fn escape_json_text(text: &str, output: &mut String) {
    for character in text.chars() {
        match character {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            '\u{08}' => output.push_str("\\b"),
            '\u{0c}' => output.push_str("\\f"),
            '<' => output.push_str("\\u003c"),
            '>' => output.push_str("\\u003e"),
            '&' => output.push_str("\\u0026"),
            '\u{2028}' => output.push_str("\\u2028"),
            '\u{2029}' => output.push_str("\\u2029"),
            c if (c as u32) < 0x20 => output.push_str(&format!("\\u{:04x}", c as u32)),
            _ => output.push(character),
        }
    }
}

fn inspect_json(structure: &RawStructure, indent: usize) -> String {
    let pad = " ".repeat(indent);
    let child_pad = " ".repeat(indent + 4);
    let mut output = String::new();
    output.push_str("{\n");
    output.push_str(&format!(
        "{child_pad}\"name\": {},\n",
        json_escape(&structure.name)
    ));
    if structure.children.is_empty() {
        output.push_str(&format!("{child_pad}\"keyN\": {}\n", structure.key_n));
        output.push_str(&format!("{pad}}}"));
        return output;
    }
    output.push_str(&format!("{child_pad}\"keyN\": {},\n", structure.key_n));
    output.push_str(&format!("{child_pad}\"buckets\": [\n"));
    for (index, child) in structure.children.iter().enumerate() {
        output.push_str(&format!(
            "{}{}",
            " ".repeat(indent + 8),
            inspect_json(child, indent + 8)
        ));
        if index + 1 < structure.children.len() {
            output.push(',');
        }
        output.push('\n');
    }
    output.push_str(&format!("{child_pad}]\n"));
    output.push_str(&format!("{pad}}}"));
    output
}

fn kv_auto(bytes: &[u8]) -> String {
    if is_printable(bytes) {
        String::from_utf8_lossy(bytes).into_owned()
    } else {
        hex_encode(bytes)
    }
}

fn command_inspect(args: &[String]) {
    let parsed = match parse_flags(args, &[], &["h"]) {
        Ok(parsed) => parsed,
        Err(error) => cobra_fail(&error, INSPECT_USAGE),
    };
    if parsed.bools.contains("h") {
        println!("inspect the structure of the database\n\n{INSPECT_USAGE}");
        return;
    }
    if parsed.positional.len() != 1 {
        cobra_fail(
            &format!("accepts 1 arg(s), received {}", parsed.positional.len()),
            INSPECT_USAGE,
        );
    }
    let path = &parsed.positional[0];
    let db = match DB::open_with(path, Options::default().read_only(true)) {
        Ok(db) => db,
        Err(error) => cobra_fail(&error.to_string(), INSPECT_USAGE),
    };
    let mut json = String::new();
    let result = db.view(|tx| {
        // The reference CLI prints `tx.Inspect()`, whose names are the raw
        // bucket keys; keep the raw bytes so non-UTF-8 names encode exactly.
        let cursor = tx.cursor();
        let lookup = |key: &[u8]| tx.bucket(key);
        let structure = inspect_walk(&cursor, &lookup, b"root");
        json = inspect_json(&structure, 0);
        Ok(())
    });
    let _ = db.close();
    if let Err(error) = result {
        cobra_fail(&error.to_string(), INSPECT_USAGE);
    }
    println!("{json}");
}

const CHECK_USAGE: &str = "  bbolt check <bbolt-file> [flags]\n\nFlags:\n      --from-page uint   check db integrity starting from the given page ID\n  -h, --help             help for check\n";
const INSPECT_USAGE: &str =
    "  bbolt inspect <bbolt-file> [flags]\n\nFlags:\n  -h, --help   help for inspect\n";

fn command_check(args: &[String]) {
    let parsed = match parse_flags(args, &["from-page"], &["h"]) {
        Ok(parsed) => parsed,
        Err(error) => cobra_fail(&error, CHECK_USAGE),
    };
    if parsed.bools.contains("h") {
        println!("verify integrity of bbolt database data\n\n{CHECK_USAGE}");
        return;
    }
    if parsed.positional.len() != 1 {
        cobra_fail(
            &format!("accepts 1 arg(s), received {}", parsed.positional.len()),
            CHECK_USAGE,
        );
    }
    let from_page = parsed
        .values
        .get("from-page")
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(0);
    let path = &parsed.positional[0];
    let db = match DB::open_with(
        path,
        Options::default().read_only(true).pre_load_freelist(true),
    ) {
        Ok(db) => db,
        Err(error) => cobra_fail(&error.to_string(), CHECK_USAGE),
    };
    let mut count = 0usize;
    let result = db.view(|tx| {
        let options = CheckOptions {
            page_id: (from_page != 0).then_some(from_page),
            key_to_string: kv_auto,
            value_to_string: kv_auto,
        };
        for error in tx.check(options) {
            println!("{}", error.message);
            count += 1;
        }
        if count > 0 {
            println!("{count} errors found");
            return Err(boltdb::Error::IncompatibleValue);
        }
        println!("OK");
        Ok(())
    });
    let _ = db.close();
    if let Err(error) = result {
        if count > 0 {
            cobra_fail("invalid value", CHECK_USAGE);
        }
        cobra_fail(&error.to_string(), CHECK_USAGE);
    }
}

fn command_version() {
    let go_os = match std::env::consts::OS {
        "macos" => "darwin",
        other => other,
    };
    let go_arch = match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        "x86" => "386",
        other => other,
    };
    println!("bbolt Version: 1.4.0-alpha.0");
    println!("Go Version: rustc");
    println!("Go OS/Arch: {go_os}/{go_arch}");
}

fn command_surgery(args: &[String]) {
    #[cfg(feature = "surgery")]
    surgery_run(args);
    #[cfg(not(feature = "surgery"))]
    {
        let _ = args;
        unknown_command("surgery");
    }
}

#[cfg(feature = "surgery")]
const SURGERY_USAGE: &str = "surgery related commands\n\nUsage:\n  bbolt surgery [command]\n\nAvailable Commands:\n  clear-page          Clears all elements from the given page, which can be a branch or leaf page\n  clear-page-elements Clears elements from the given page, which can be a branch or leaf page\n  copy-page           Copy page from the source page Id to the destination page Id\n  freelist            freelist related surgery commands\n  meta                meta page related surgery commands\n  revert-meta-page    Revert the meta page to revert the changes performed by the latest transaction\n\nFlags:\n  -h, --help   help for surgery\n\nUse \"bbolt surgery [command] --help\" for more information about a command.\n";

#[cfg(feature = "surgery")]
const SURGERY_COPY_PAGE_USAGE: &str = "  bbolt surgery copy-page <bbolt-file> [flags]\n\nFlags:\n      --from-page uint   source page Id\n  -h, --help             help for copy-page\n      --output string    path to the filePath db file\n      --to-page uint     destination page Id\n";
#[cfg(feature = "surgery")]
const SURGERY_CLEAR_PAGE_USAGE: &str = "  bbolt surgery clear-page <bbolt-file> [flags]\n\nFlags:\n  -h, --help            help for clear-page\n      --output string   path to the filePath db file\n      --pageId uint     page Id\n";
#[cfg(feature = "surgery")]
const SURGERY_CLEAR_ELEMENTS_USAGE: &str = "  bbolt surgery clear-page-elements <bbolt-file> [flags]\n\nFlags:\n      --from-index int   start element index (included) to clear, starting from 0\n  -h, --help             help for clear-page-elements\n      --output string    path to the filePath db file\n      --pageId uint      page id\n      --to-index int     end element index (excluded) to clear, starting from 0, -1 means to the end of page\n";
#[cfg(feature = "surgery")]
const SURGERY_REVERT_USAGE: &str = "  bbolt surgery revert-meta-page <bbolt-file> [flags]\n\nFlags:\n  -h, --help            help for revert-meta-page\n      --output string   path to the filePath db file\n";
#[cfg(feature = "surgery")]
const SURGERY_ABANDON_USAGE: &str = "  bbolt surgery freelist abandon <bbolt-file> [flags]\n\nFlags:\n  -h, --help            help for abandon\n      --output string   path to the filePath db file\n";
#[cfg(feature = "surgery")]
const SURGERY_REBUILD_USAGE: &str = "  bbolt surgery freelist rebuild <bbolt-file> [flags]\n\nFlags:\n  -h, --help            help for rebuild\n      --output string   path to the filePath db file\n";
#[cfg(feature = "surgery")]
const SURGERY_META_VALIDATE_USAGE: &str = "  bbolt surgery meta validate <bbolt-file> [flags]\n\nFlags:\n  -h, --help   help for validate\n";
#[cfg(feature = "surgery")]
const SURGERY_META_UPDATE_USAGE: &str = "  bbolt surgery meta update <bbolt-file> [flags]\n\nFlags:\n      --fields strings     comma separated list of fields (supported fields: pageSize, root, freelist and pgid) to be updated, and each item is a colon-separated key-value pair\n  -h, --help               help for update\n      --meta-page uint32   the meta page ID to operate on, valid values are 0 and 1\n      --output string      path to the filePath db file\n";

#[cfg(feature = "surgery")]
fn surgery_run(args: &[String]) {
    if args.is_empty() {
        print!("{SURGERY_USAGE}");
        return;
    }
    let command = args[0].as_str();
    let rest = &args[1..];
    match command {
        "-h" | "--help" | "help" => print!("{SURGERY_USAGE}"),
        "revert-meta-page" | "revert-meta" => surgery_revert(rest),
        "copy-page" => surgery_copy(rest),
        "clear-page" => surgery_clear(rest),
        "clear-page-elements" => surgery_clear_elements(rest),
        "freelist" => surgery_freelist(rest),
        "meta" => surgery_meta(rest),
        other => unknown_command(&format!("surgery {other}")),
    }
}

#[cfg(feature = "surgery")]
fn surgery_source_path(path: &str) -> Result<(), String> {
    match fs::metadata(path) {
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Err(format!("source database file \"{path}\" doesn't exist"))
        }
        Err(error) => Err(format!(
            "failed to open source database file \"{path}\": {error}"
        )),
    }
}

#[cfg(feature = "surgery")]
fn surgery_check_args(parsed: &Parsed, usage: &str, required: &[&str], command: &str) {
    if parsed.positional.len() != 1 {
        cobra_fail(
            &format!("accepts 1 arg(s), received {}", parsed.positional.len()),
            usage,
        );
    }
    let mut missing: Vec<&str> = required
        .iter()
        .copied()
        .filter(|flag| !parsed.values.contains_key(*flag))
        .collect();
    missing.sort_unstable();
    if !missing.is_empty() {
        let list = missing
            .iter()
            .map(|flag| format!("\"{flag}\""))
            .collect::<Vec<_>>()
            .join(", ");
        cobra_fail(&format!("required flag(s) {list} not set"), usage);
    }
    let _ = command;
}

#[cfg(feature = "surgery")]
fn surgery_parse(
    args: &[String],
    value_flags: &[&str],
    bool_flags: &[&str],
    usage: &str,
) -> Parsed {
    match parse_flags(args, value_flags, bool_flags) {
        Ok(parsed) => parsed,
        Err(error) => cobra_fail(&error, usage),
    }
}

#[cfg(feature = "surgery")]
fn surgery_output_path(parsed: &Parsed, usage: &str) -> String {
    let output = parsed.values.get("output").cloned().unwrap_or_default();
    if output.is_empty() {
        cobra_fail(
            "output database path wasn't given, specify output database file path with --output option",
            usage,
        );
    }
    output
}

#[cfg(feature = "surgery")]
fn surgery_revert(args: &[String]) {
    let parsed = surgery_parse(args, &["output"], &["h"], SURGERY_REVERT_USAGE);
    if parsed.bools.contains("h") {
        println!(
            "Revert the meta page to revert the changes performed by the latest transaction\n\nUsage:\n{SURGERY_REVERT_USAGE}"
        );
        return;
    }
    surgery_check_args(
        &parsed,
        SURGERY_REVERT_USAGE,
        &["output"],
        "revert-meta-page",
    );
    if let Err(error) = surgery_source_path(&parsed.positional[0]) {
        cobra_fail(&error, SURGERY_REVERT_USAGE);
    }
    let output = surgery_output_path(&parsed, SURGERY_REVERT_USAGE);
    if let Err(error) = fs::copy(&parsed.positional[0], &output) {
        cobra_fail(
            &format!("[revert-meta-page] copy file failed: {error}"),
            SURGERY_REVERT_USAGE,
        );
    }
    if let Err(error) = boltdb::surgery::revert_meta_page(Path::new(&output)) {
        cobra_fail(
            &format!("revert-meta-page command failed: {error}"),
            SURGERY_REVERT_USAGE,
        );
    }
    println!("The meta page is reverted.");
}

#[cfg(feature = "surgery")]
fn surgery_copy(args: &[String]) {
    let parsed = surgery_parse(
        args,
        &["output", "from-page", "to-page"],
        &["h"],
        SURGERY_COPY_PAGE_USAGE,
    );
    if parsed.bools.contains("h") {
        println!(
            "Copy page from the source page Id to the destination page Id\n\nUsage:\n{SURGERY_COPY_PAGE_USAGE}"
        );
        return;
    }
    surgery_check_args(
        &parsed,
        SURGERY_COPY_PAGE_USAGE,
        &["from-page", "output", "to-page"],
        "copy-page",
    );
    let source_id: u64 = parsed
        .values
        .get("from-page")
        .and_then(|value| value.parse().ok())
        .unwrap_or_else(|| cobra_fail("invalid argument for --from-page", SURGERY_COPY_PAGE_USAGE));
    let destination_id: u64 = parsed
        .values
        .get("to-page")
        .and_then(|value| value.parse().ok())
        .unwrap_or_else(|| cobra_fail("invalid argument for --to-page", SURGERY_COPY_PAGE_USAGE));
    if source_id == destination_id {
        cobra_fail(
            &format!("'--from-page' and '--to-page' have the same value: {source_id}"),
            SURGERY_COPY_PAGE_USAGE,
        );
    }
    if let Err(error) = surgery_source_path(&parsed.positional[0]) {
        cobra_fail(&error, SURGERY_COPY_PAGE_USAGE);
    }
    let output = surgery_output_path(&parsed, SURGERY_COPY_PAGE_USAGE);
    if let Err(error) = fs::copy(&parsed.positional[0], &output) {
        cobra_fail(
            &format!("[copy-page] copy file failed: {error}"),
            SURGERY_COPY_PAGE_USAGE,
        );
    }
    if let Err(error) = boltdb::surgery::copy_page(Path::new(&output), source_id, destination_id) {
        cobra_fail(
            &format!("copy-page command failed: {error}"),
            SURGERY_COPY_PAGE_USAGE,
        );
    }
    if meta_freelist_persisted(&output).unwrap_or(false) {
        println!("WARNING: the free list might have changed.");
        println!("Please consider executing `./bbolt surgery freelist abandon ...`");
    }
    println!("The page {source_id} was successfully copied to page {destination_id}");
}

#[cfg(feature = "surgery")]
fn meta_freelist_persisted(path: &str) -> Result<bool, String> {
    let (page_size, _) = read_meta_head(path)?;
    let mut file = File::open(path).map_err(|error| error.to_string())?;
    let mut page = vec![0u8; page_size];
    file.read_exact(&mut page)
        .map_err(|error| error.to_string())?;
    let txid0 = read_u64(&page, 64).ok_or("short meta page")?;
    let freelist0 = read_u64(&page, 48).ok_or("short meta page")?;
    file.seek(SeekFrom::Start(page_size as u64))
        .map_err(|error| error.to_string())?;
    let mut page1 = vec![0u8; page_size];
    file.read_exact(&mut page1)
        .map_err(|error| error.to_string())?;
    let txid1 = read_u64(&page1, 64).ok_or("short meta page")?;
    let freelist1 = read_u64(&page1, 48).ok_or("short meta page")?;
    let freelist = if txid0 > txid1 { freelist0 } else { freelist1 };
    Ok(freelist != u64::MAX)
}

#[cfg(feature = "surgery")]
fn surgery_clear(args: &[String]) {
    let parsed = surgery_parse(
        args,
        &["output", "pageId"],
        &["h"],
        SURGERY_CLEAR_PAGE_USAGE,
    );
    if parsed.bools.contains("h") {
        println!(
            "Clears all elements from the given page, which can be a branch or leaf page\n\nUsage:\n{SURGERY_CLEAR_PAGE_USAGE}"
        );
        return;
    }
    surgery_check_args(
        &parsed,
        SURGERY_CLEAR_PAGE_USAGE,
        &["output", "pageId"],
        "clear-page",
    );
    let page_id: u64 = parsed
        .values
        .get("pageId")
        .and_then(|value| value.parse().ok())
        .unwrap_or_else(|| cobra_fail("invalid argument for --pageId", SURGERY_CLEAR_PAGE_USAGE));
    if page_id < 2 {
        cobra_fail(
            &format!("the pageId must be at least 2, but got {page_id}"),
            SURGERY_CLEAR_PAGE_USAGE,
        );
    }
    if let Err(error) = surgery_source_path(&parsed.positional[0]) {
        cobra_fail(&error, SURGERY_CLEAR_PAGE_USAGE);
    }
    let output = surgery_output_path(&parsed, SURGERY_CLEAR_PAGE_USAGE);
    if let Err(error) = fs::copy(&parsed.positional[0], &output) {
        cobra_fail(
            &format!("[clear-page] copy file failed: {error}"),
            SURGERY_CLEAR_PAGE_USAGE,
        );
    }
    let need_abandon = match boltdb::surgery::clear_page(Path::new(&output), page_id, false) {
        Ok(need) => need,
        Err(error) => cobra_fail(
            &format!("clear-page command failed: {error}"),
            SURGERY_CLEAR_PAGE_USAGE,
        ),
    };
    if need_abandon {
        println!(
            "WARNING: The clearing has abandoned some pages that are not yet referenced from free list."
        );
        println!("Please consider executing `./bbolt surgery freelist abandon ...`");
    }
    println!("The page ({page_id}) was cleared");
}

#[cfg(feature = "surgery")]
fn surgery_clear_elements(args: &[String]) {
    let parsed = surgery_parse(
        args,
        &["output", "pageId", "from-index", "to-index"],
        &["h"],
        SURGERY_CLEAR_ELEMENTS_USAGE,
    );
    if parsed.bools.contains("h") {
        println!(
            "Clears elements from the given page, which can be a branch or leaf page\n\nUsage:\n{SURGERY_CLEAR_ELEMENTS_USAGE}"
        );
        return;
    }
    surgery_check_args(
        &parsed,
        SURGERY_CLEAR_ELEMENTS_USAGE,
        &["from-index", "output", "pageId", "to-index"],
        "clear-page-elements",
    );
    let page_id: u64 = parsed
        .values
        .get("pageId")
        .and_then(|value| value.parse().ok())
        .unwrap_or_else(|| {
            cobra_fail(
                "invalid argument for --pageId",
                SURGERY_CLEAR_ELEMENTS_USAGE,
            )
        });
    let start: i64 = parsed
        .values
        .get("from-index")
        .and_then(|value| value.parse().ok())
        .unwrap_or_else(|| {
            cobra_fail(
                "invalid argument for --from-index",
                SURGERY_CLEAR_ELEMENTS_USAGE,
            )
        });
    let end: i64 = parsed
        .values
        .get("to-index")
        .and_then(|value| value.parse().ok())
        .unwrap_or_else(|| {
            cobra_fail(
                "invalid argument for --to-index",
                SURGERY_CLEAR_ELEMENTS_USAGE,
            )
        });
    if page_id < 2 {
        cobra_fail(
            &format!("the pageId must be at least 2, but got {page_id}"),
            SURGERY_CLEAR_ELEMENTS_USAGE,
        );
    }
    if let Err(error) = surgery_source_path(&parsed.positional[0]) {
        cobra_fail(&error, SURGERY_CLEAR_ELEMENTS_USAGE);
    }
    let output = surgery_output_path(&parsed, SURGERY_CLEAR_ELEMENTS_USAGE);
    if let Err(error) = fs::copy(&parsed.positional[0], &output) {
        cobra_fail(
            &format!("[clear-page-element] copy file failed: {error}"),
            SURGERY_CLEAR_ELEMENTS_USAGE,
        );
    }
    let need_abandon = match boltdb::surgery::clear_page_elements(
        Path::new(&output),
        page_id,
        start,
        end,
        false,
    ) {
        Ok(need) => need,
        Err(error) => cobra_fail(
            &format!("clear-page-element command failed: {error}"),
            SURGERY_CLEAR_ELEMENTS_USAGE,
        ),
    };
    if need_abandon {
        println!(
            "WARNING: The clearing has abandoned some pages that are not yet referenced from free list."
        );
        println!("Please consider executing `./bbolt surgery freelist abandon ...`");
    }
    println!("All elements in [{start}, {end}) in page {page_id} were cleared");
}

#[cfg(feature = "surgery")]
fn surgery_freelist(args: &[String]) {
    if args.is_empty() || matches!(args[0].as_str(), "-h" | "--help" | "help") {
        print!(
            "freelist related surgery commands\n\nUsage:\n  bbolt surgery freelist [command]\n\nAvailable Commands:\n  abandon     Abandon the freelist from both meta pages\n  rebuild     Rebuild the freelist\n\nFlags:\n  -h, --help   help for freelist\n\nUse \"bbolt surgery freelist [command] --help\" for more information about a command.\n"
        );
        return;
    }
    let subcommand = args[0].as_str();
    let rest = &args[1..];
    match subcommand {
        "abandon" => {
            let parsed = surgery_parse(rest, &["output"], &["h"], SURGERY_ABANDON_USAGE);
            if parsed.bools.contains("h") {
                println!(
                    "Abandon the freelist from both meta pages\n\nUsage:\n{SURGERY_ABANDON_USAGE}"
                );
                return;
            }
            surgery_check_args(&parsed, SURGERY_ABANDON_USAGE, &["output"], "abandon");
            if let Err(error) =
                surgery_source_path(parsed.positional.first().map(String::as_str).unwrap_or(""))
            {
                cobra_fail(&error, SURGERY_ABANDON_USAGE);
            }
            let output = surgery_output_path(&parsed, SURGERY_ABANDON_USAGE);
            if let Err(error) = fs::copy(&parsed.positional[0], &output) {
                cobra_fail(
                    &format!("[freelist abandon] copy file failed: {error}"),
                    SURGERY_ABANDON_USAGE,
                );
            }
            if let Err(error) = boltdb::surgery::freelist_abandon(Path::new(&output)) {
                cobra_fail(
                    &format!("abandom-freelist command failed: {error}"),
                    SURGERY_ABANDON_USAGE,
                );
            }
            println!("The freelist was abandoned in both meta pages.");
            println!(
                "It may cause some delay on next startup because bbolt needs to scan the whole db to reconstruct the free list."
            );
        }
        "rebuild" => {
            let parsed = surgery_parse(rest, &["output"], &["h"], SURGERY_REBUILD_USAGE);
            if parsed.bools.contains("h") {
                println!("Rebuild the freelist\n\nUsage:\n{SURGERY_REBUILD_USAGE}");
                return;
            }
            surgery_check_args(&parsed, SURGERY_REBUILD_USAGE, &["output"], "rebuild");
            if let Err(error) =
                surgery_source_path(parsed.positional.first().map(String::as_str).unwrap_or(""))
            {
                cobra_fail(&error, SURGERY_REBUILD_USAGE);
            }
            if meta_freelist_persisted(&parsed.positional[0]).unwrap_or(false) {
                cobra_fail(
                    "the file already has freelist, please consider to abandon the freelist to forcibly rebuild it",
                    SURGERY_REBUILD_USAGE,
                );
            }
            let output = surgery_output_path(&parsed, SURGERY_REBUILD_USAGE);
            if let Err(error) = fs::copy(&parsed.positional[0], &output) {
                cobra_fail(
                    &format!("[freelist rebuild] copy file failed: {error}"),
                    SURGERY_REBUILD_USAGE,
                );
            }
            if let Err(error) = boltdb::surgery::freelist_rebuild(Path::new(&output)) {
                cobra_fail(
                    &format!("[freelist rebuild] open db file failed: {error}"),
                    SURGERY_REBUILD_USAGE,
                );
            }
            println!("The freelist was successfully rebuilt.");
        }
        other => unknown_command(&format!("surgery freelist {other}")),
    }
}

#[cfg(feature = "surgery")]
fn surgery_meta(args: &[String]) {
    if args.is_empty() || matches!(args[0].as_str(), "-h" | "--help" | "help") {
        print!(
            "meta page related surgery commands\n\nUsage:\n  bbolt surgery meta [command]\n\nAvailable Commands:\n  update      Update fields in meta pages\n  validate    Validate both meta pages\n\nFlags:\n  -h, --help   help for meta\n\nUse \"bbolt surgery meta [command] --help\" for more information about a command.\n"
        );
        return;
    }
    let subcommand = args[0].as_str();
    let rest = &args[1..];
    match subcommand {
        "validate" => {
            let parsed = surgery_parse(rest, &[], &["h"], SURGERY_META_VALIDATE_USAGE);
            if parsed.bools.contains("h") {
                println!("Validate both meta pages\n\nUsage:\n{SURGERY_META_VALIDATE_USAGE}");
                return;
            }
            surgery_check_args(&parsed, SURGERY_META_VALIDATE_USAGE, &[], "validate");
            if let Err(error) = surgery_source_path(&parsed.positional[0]) {
                cobra_fail(&error, SURGERY_META_VALIDATE_USAGE);
            }
            match boltdb::surgery::meta_validate_reasons(Path::new(&parsed.positional[0])) {
                Ok(reasons) => {
                    for (index, reason) in reasons.iter().enumerate() {
                        match reason {
                            None => println!("The meta page {index} is valid!"),
                            Some(reason) => {
                                println!("WARNING: The meta page {index} isn't valid: {reason}!")
                            }
                        }
                    }
                }
                Err(error) => cobra_fail(&error.to_string(), SURGERY_META_VALIDATE_USAGE),
            }
        }
        "update" => {
            let parsed = surgery_parse(
                rest,
                &["output", "fields", "meta-page"],
                &["h"],
                SURGERY_META_UPDATE_USAGE,
            );
            if parsed.bools.contains("h") {
                println!("Update fields in meta pages\n\nUsage:\n{SURGERY_META_UPDATE_USAGE}");
                return;
            }
            surgery_check_args(&parsed, SURGERY_META_UPDATE_USAGE, &["output"], "update");
            let meta_page: u32 = parsed
                .values
                .get("meta-page")
                .and_then(|value| value.parse().ok())
                .unwrap_or(0);
            if meta_page > 1 {
                cobra_fail(
                    &format!("invalid meta page id: {meta_page}"),
                    SURGERY_META_UPDATE_USAGE,
                );
            }
            let fields_raw = parsed.values.get("fields").cloned().unwrap_or_default();
            let mut updates: Vec<(String, u64)> = Vec::new();
            if !fields_raw.is_empty() {
                for field in fields_raw.split(',') {
                    let Some((key, value)) = field.split_once(':') else {
                        cobra_fail(
                            &format!("invalid key-value pair: {field}"),
                            SURGERY_META_UPDATE_USAGE,
                        );
                    };
                    if !matches!(key, "pageSize" | "root" | "freelist" | "pgid") {
                        cobra_fail(
                            &format!("field \"{key}\" isn't allowed to be updated"),
                            SURGERY_META_UPDATE_USAGE,
                        );
                    }
                    let value: u64 = match value.parse() {
                        Ok(value) => value,
                        Err(_) => cobra_fail(
                            &format!("invalid value \"{value}\" for field \"{key}\""),
                            SURGERY_META_UPDATE_USAGE,
                        ),
                    };
                    updates.push((key.to_string(), value));
                }
            }
            if let Err(error) = surgery_source_path(&parsed.positional[0]) {
                cobra_fail(&error, SURGERY_META_UPDATE_USAGE);
            }
            let output = surgery_output_path(&parsed, SURGERY_META_UPDATE_USAGE);
            if let Err(error) = fs::copy(&parsed.positional[0], &output) {
                cobra_fail(
                    &format!("[meta update] copy file failed: {error}"),
                    SURGERY_META_UPDATE_USAGE,
                );
            }
            let before = fs::read(&output).unwrap_or_default();
            let refs: Vec<(&str, u64)> = updates
                .iter()
                .map(|(key, value)| (key.as_str(), *value))
                .collect();
            if let Err(error) = boltdb::surgery::meta_update(Path::new(&output), meta_page, &refs) {
                cobra_fail(
                    &format!("read meta page {meta_page} failed: {error}"),
                    SURGERY_META_UPDATE_USAGE,
                );
            }
            let after = fs::read(&output).unwrap_or_default();
            if before == after {
                println!("Nothing changed!");
            } else {
                println!("The meta page {meta_page} has been updated!");
            }
        }
        other => unknown_command(&format!("surgery meta {other}")),
    }
}

fn unknown_command(command: &str) -> ! {
    eprintln!("Error: unknown command \"{command}\" for \"bbolt\"");
    eprintln!("Run 'bbolt --help' for usage.");
    process::exit(1);
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() || args[0].starts_with('-') {
        eprintln!("{MAIN_USAGE}");
        process::exit(2);
    }
    match args[0].as_str() {
        "help" => {
            eprintln!("{MAIN_USAGE}");
            process::exit(2);
        }
        "info" => command_info(&args[1..]),
        "stats" => command_stats(&args[1..]),
        "dump" => command_dump(&args[1..]),
        "page" => command_page(&args[1..]),
        "page-item" => command_page_item(&args[1..]),
        "buckets" => command_buckets(&args[1..]),
        "keys" => command_keys(&args[1..]),
        "get" => command_get(&args[1..]),
        "pages" => command_pages(&args[1..]),
        "bench" => command_bench(&args[1..]),
        "compact" => command_compact(&args[1..]),
        "check" => command_check(&args[1..]),
        "inspect" => command_inspect(&args[1..]),
        "version" => command_version(),
        "surgery" => command_surgery(&args[1..]),
        other => unknown_command(other),
    }
}

fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h = [
        0x6a09e667u32,
        0xbb67ae85,
        0x3c6ef372,
        0xa54ff53a,
        0x510e527f,
        0x9b05688c,
        0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64) * 8;
    let mut message = data.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in message.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, word) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let mut a = h[0];
        let mut b = h[1];
        let mut c = h[2];
        let mut d = h[3];
        let mut e = h[4];
        let mut f = h[5];
        let mut g = h[6];
        let mut hh = h[7];
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    let mut output = [0u8; 32];
    for (index, word) in h.iter().enumerate() {
        output[index * 4..index * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    output
}

//! The device list as an Excel or CSV file.
use crate::device::Device;
use c4_ctx::{AreaError, AreaResult};
use chrono::{Local, TimeZone};
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};

type Cell = fn(&Device) -> String;
const COLUMNS: &[(&str, f64, Cell)] = &[
    ("Name", 28.0, |d| d.name.clone()),
    ("Kind", 14.0, |d| d.kind.clone()),
    ("Maker", 20.0, |d| d.maker.clone()),
    ("Model", 20.0, |d| d.model.clone()),
    ("IP address", 15.0, |d| d.ip.clone()),
    ("Other addresses", 15.0, |d| d.also.join(", ")),
    ("MAC address", 18.0, |d| d.mac.clone()),
    ("Serial number", 20.0, |d| d.serial.clone()),
    ("Firmware", 16.0, |d| d.firmware.clone()),
    ("Services", 40.0, |d| crate::services::long(&d.answers)),
    ("Open ports", 26.0, |d| d.ports.keys().map(u16::to_string).collect::<Vec<_>>().join(", ")),
    ("State", 12.0, |d| match d.mark.as_str() {
        "" => "Here".into(),
        "unchecked" => "Not checked".into(),
        "gone" => "Did not answer".into(),
        m => m[..1].to_uppercase() + &m[1..],
    }),
    ("Problems", 40.0, |d| d.problems.iter().chain(&d.changes).cloned().collect::<Vec<_>>().join("; ")),
    ("Notes", 30.0, |d| d.note.clone()),
    ("Found by", 26.0, |d| d.via.iter().cloned().collect::<Vec<_>>().join(", ")),
    ("Reached over", 24.0, |d| d.over.clone()),
    ("Last seen", 18.0, |d| when(d.last_seen)),
];

pub fn when(ms: i64) -> String {
    Local.timestamp_millis_opt(ms).single().filter(|_| ms > 0).map_or(String::new(), |t| t.format("%Y-%m-%d %H:%M").to_string())
}

/// A cell that starts with one of these is run as a formula by Excel. A device can choose its
/// own name, so that must not happen.
fn csv(s: &str) -> String {
    let s = if s.starts_with(['=', '+', '-', '@', '\t', '\r']) { format!("'{s}") } else { s.to_string() };
    if s.contains([',', '"', '\n', '\r', ';']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s }
}

pub fn to_csv(devices: &[Device]) -> String {
    // The mark at the start tells Excel that the letters are UTF-8.
    let mut out = String::from("\u{feff}");
    out += &COLUMNS.iter().map(|c| c.0).collect::<Vec<_>>().join(",");
    for d in devices {
        out += "\r\n";
        out += &COLUMNS.iter().map(|c| csv(&(c.2)(d))).collect::<Vec<_>>().join(",");
    }
    out + "\r\n"
}

fn to_xlsx(devices: &[Device], job: &str) -> Result<Vec<u8>, rust_xlsxwriter::XlsxError> {
    use rust_xlsxwriter::{Color, Format, Table, TableColumn, TableStyle, Workbook};
    let mut book = Workbook::new();
    let title: String = job.chars().filter(|c| !"[]:*?/\\'".contains(*c)).take(31).collect();
    let sheet = book.add_worksheet().set_name(if title.trim().is_empty() { "Devices" } else { &title })?;
    let bad = Format::new().set_font_color(Color::RGB(0xB42318));
    for (c, (_, w, _)) in COLUMNS.iter().enumerate() {
        sheet.set_column_width(c as u16, *w)?;
    }
    for (r, d) in devices.iter().enumerate() {
        for (c, (name, _, get)) in COLUMNS.iter().enumerate() {
            // Written as text, never as a formula.
            let v = get(d);
            if *name == "Problems" { sheet.write_string_with_format(r as u32 + 1, c as u16, v, &bad)? } else { sheet.write_string(r as u32 + 1, c as u16, v)? };
        }
    }
    let columns: Vec<TableColumn> = COLUMNS.iter().map(|c| TableColumn::new().set_header(c.0)).collect();
    let table = Table::new().set_columns(&columns).set_style(TableStyle::Light1);
    sheet.add_table(0, 0, devices.len().max(1) as u32, COLUMNS.len() as u16 - 1, &table)?;
    sheet.set_freeze_panes(1, 1)?;
    book.save_to_buffer()
}

/// Where it goes when nobody said: Documents, with the job and the day in the name.
fn usual_place(job: &str, kind: &str) -> PathBuf {
    let dir = dirs::document_dir().or_else(dirs::home_dir).unwrap_or_else(std::env::temp_dir);
    let job: String = job.chars().map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { '-' }).collect();
    dir.join(format!("{} devices {}.{kind}", job.trim(), Local::now().format("%Y-%m-%d")))
}
/// Never over an older file: "name (2)".
pub fn free(p: PathBuf) -> PathBuf {
    if !p.exists() {
        return p;
    }
    let stem = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (2..).map(|n| p.with_file_name(format!("{stem} ({n}){ext}"))).find(|p| !p.exists()).unwrap()
}

pub fn write(devices: &[Device], job: &str, format: &str, path: Option<&str>) -> AreaResult<PathBuf> {
    let kind = match (format, path.and_then(|p| Path::new(p).extension()).and_then(|e| e.to_str())) {
        (_, Some("csv")) | ("csv", None) => "csv",
        (_, Some("xlsx")) | ("xlsx" | "excel" | "", None) => "xlsx",
        _ => return Err(AreaError::bad_request("The file can be xlsx (Excel) or csv.")),
    };
    let mut devices = devices.to_vec();
    devices.sort_by_key(|d| d.ip.parse::<Ipv4Addr>().map(u32::from).unwrap_or(u32::MAX));
    let data = if kind == "csv" { to_csv(&devices).into_bytes() } else { to_xlsx(&devices, job).map_err(|e| AreaError::internal(format!("The Excel file could not be made: {e}")))? };
    let p = free(path.map_or_else(|| usual_place(job, kind), PathBuf::from));
    std::fs::write(&p, data).map_err(|e| AreaError::new(500, "file", format!("{} could not be written: {e}", p.display())))?;
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_name_cannot_become_a_formula() {
        let d = Device { name: "=HYPERLINK(\"x\")".into(), ip: "10.77.0.9".into(), ..Default::default() };
        let t = to_csv(&[d.clone()]);
        assert!(t.contains("\"'=HYPERLINK(\"\"x\"\")\""), "{t}");
        let x = to_xlsx(&[d], "Lake: House").unwrap();
        assert_eq!(&x[..2], b"PK");
        let mut d = Device { ip: "192.0.2.9".into(), ports: [(22, String::new()), (80, String::new())].into(), ..Default::default() };
        d.settle();
        assert!(to_csv(&[d]).contains("\"SSH (22), Web page (80)\",\"22, 80\""), "the services stand there in words");
    }

    #[test]
    fn never_writes_over_a_file() {
        let dir = std::env::temp_dir().join(format!("c4net-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("list.csv");
        let a = write(&[], "x", "", p.to_str()).unwrap();
        let b = write(&[], "x", "", p.to_str()).unwrap();
        assert!(a == p && b.ends_with("list (2).csv"));
        assert!(write(&[], "x", "", dir.join("x.exe").to_str()).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}

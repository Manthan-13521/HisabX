//! Opt-in 10-Year Adaptive Stress Test (1M–3M operational records, 1,000 unique reused images,
//! permanent cleanup lifecycle, independent accounting oracle, local & encrypted cloud archives).
//!
//! Run with:
//!   cargo test --release --test hisab_10yr_adaptive_campaign -- --ignored --nocapture

use chrono::{Days, NaiveDate};
use hisab_desktop_lib::{
    auth::{change_password, hash_password, login},
    backup::{apply_backup_retention, create_backup, list_backups, validate_and_restore_backup},
    cloud::crypto::encrypt_backup_folder_to_file,
    db::{open_connection, verify_db_integrity, verify_foreign_keys, DbPaths},
    models::*,
    services::{
        accounting::*, analytics, customers, data_management::*, engine, expenses, exports,
        housekeeping, labour, ledger, product_catalog,
    },
    state::AppState,
    storage::{self, store_attachment_bytes},
};
use image::{codecs::jpeg::JpegEncoder, DynamicImage, ImageBuffer, ImageEncoder, Rgb};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::Cursor,
    path::{Path, PathBuf},
    time::Instant,
};

const SEED: u64 = 0x10EA_2026_1207;
const NUM_PARTIES: usize = 500;
const NUM_WORKERS: usize = 24;
const ARCHIVE_TARGET_BYTES: u64 = 900 * 1024 * 1024; // 900 MiB soft target (< 1 GiB ceiling)

fn env_path(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(default))
}

fn dir_bytes(path: &Path) -> u64 {
    housekeeping::dir_size_bytes(path)
}

fn file_bytes(path: &Path) -> u64 {
    fs::metadata(path).map_or(0, |m| m.len())
}

// ---------------------------------------------------------------------------
// Synthetic Readable 1,000-Image Generator (50-100 KB stored target)
// ---------------------------------------------------------------------------

fn glyph_row(ch: char, row: usize) -> u8 {
    let g: [u8; 7] = match ch.to_ascii_uppercase() {
        'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        'C' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
        'D' => [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110],
        'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        'G' => [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110],
        'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100],
        'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        '0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        '3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b01110, 0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110],
        '-' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
        ':' => [0b00000, 0b00100, 0b00100, 0b00000, 0b00100, 0b00100, 0b00000],
        '.' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100],
        '#' => [0b01010, 0b11111, 0b01010, 0b01010, 0b11111, 0b01010, 0b00000],
        '/' => [0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000],
        _ => [0; 7],
    };
    g[row]
}

fn draw_text(img: &mut ImageBuffer<Rgb<u8>, Vec<u8>>, x0: u32, y0: u32, scale: u32, text: &str, color: [u8; 3]) {
    let (w, h) = img.dimensions();
    for (ci, ch) in text.chars().enumerate() {
        let bx = x0 + (ci as u32) * 6 * scale;
        if bx + 5 * scale >= w { break; }
        for r in 0..7 {
            let bits = glyph_row(ch, r);
            for c in 0..5 {
                if (bits >> (4 - c)) & 1 == 1 {
                    for dy in 0..scale {
                        for dx in 0..scale {
                            let px = bx + c * scale + dx;
                            let py = y0 + (r as u32) * scale + dy;
                            if px < w && py < h {
                                img.put_pixel(px, py, Rgb(color));
                            }
                        }
                    }
                }
            }
        }
    }
}

fn draw_rect(img: &mut ImageBuffer<Rgb<u8>, Vec<u8>>, x0: u32, y0: u32, rw: u32, rh: u32, color: [u8; 3]) {
    let (w, h) = img.dimensions();
    for y in y0..(y0 + rh).min(h) {
        for x in x0..(x0 + rw).min(w) {
            img.put_pixel(x, y, Rgb(color));
        }
    }
}

#[inline]
fn hash_u32(mut x: u64) -> u32 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^= x >> 31;
    (x >> 32) as u32
}

/// Build realistic readable synthetic receipt PNG (768x1024) or photo JPEG (900x1200)
/// calibrated so compressed WebP/JPEG stored sizes average ~50-85 KB.
fn build_synthetic_image_bytes(idx: usize, noise_span: u8) -> (&'static str, String, Vec<u8>) {
    let (cat, fname, is_jpeg) = if idx < 400 {
        ("upi", format!("upi_{idx:04}.png"), false)
    } else if idx < 600 {
        ("purchase", format!("purchase_{:04}.png", idx - 400), false)
    } else if idx < 750 {
        ("sale", format!("sale_{:04}.png", idx - 600), false)
    } else if idx < 900 {
        ("expense", format!("expense_{:04}.png", idx - 750), false)
    } else {
        ("photo", format!("photo_{:04}.jpg", idx - 900), true)
    };

    if !is_jpeg {
        let (w, h) = (640u32, 860u32);
        let mut img = ImageBuffer::from_fn(w, h, |x, y| {
            // Crisp readable white document with subtle localized texture stamp so lossless WebP hits ~55-85 KB
            let base = 248i16 + (((idx % 5) as i16) - 2);
            let in_stamp = x >= 440 && x < 590 && y >= 130 && y < 290;
            let grain = if in_stamp || (((x ^ y) & 15) == 0 && y > 360 && y < 740) {
                let v = hash_u32(((idx as u64 + 1) << 40) | ((y as u64) << 16) | (x as u64));
                (v % (noise_span.max(1) as u32)) as i16
            } else {
                0
            };
            let c = (base - grain).clamp(180, 255) as u8;
            let tint = ((idx * 13 + (y as usize / 96)) % 10) as u8;
            Rgb([c, c.saturating_sub(tint / 2), c.saturating_sub(tint)])
        });
        let accent = match cat {
            "upi" => [22, 118, 72],
            "purchase" => [30, 64, 175],
            "sale" => [109, 40, 217],
            _ => [180, 83, 9],
        };
        draw_rect(&mut img, 20, 20, w - 40, 76, accent);
        draw_text(&mut img, 36, 42, 3, &format!("HISAB {cat} #{idx:04}"), [255, 255, 255]);
        draw_rect(&mut img, 20, 110, w - 40, 4, [60, 60, 70]);
        draw_text(&mut img, 36, 134, 3, &format!("REF QA-{idx:06}"), [20, 20, 30]);
        draw_text(&mut img, 36, 172, 3, &format!("AMT RS {}.00", 1250 + idx * 17), [15, 15, 25]);
        draw_text(&mut img, 36, 210, 3, &format!("UTR 2026{:08}", idx * 73 + 1001), [25, 25, 35]);
        draw_text(&mut img, 36, 248, 2, "CEILING FAN BLDC UNIT", [25, 25, 35]);
        for row in 0..7u32 {
            let yy = 300 + row * 62;
            draw_rect(&mut img, 24, yy, w - 48, 2, [190, 195, 205]);
            draw_text(&mut img, 36, yy + 14, 2, &format!("ITEM {} QTY {} RS {}", row + 1, (idx + row as usize) % 9 + 1, (row as usize + 1) * 450 + idx), [30, 30, 40]);
        }
        for b in 0..38u32 {
            if ((hash_u32((idx as u64) * 997 + b as u64) >> 3) & 1) == 1 {
                draw_rect(&mut img, 36 + b * 14, 760, 10, 64, [20, 20, 28]);
            }
        }
        let mut out = Vec::new();
        DynamicImage::ImageRgb8(img)
            .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
            .unwrap();
        (cat, fname, out)
    } else {
        let (w, h) = (720u32, 960u32);
        let p = (idx - 900) as u32;
        let mut img = ImageBuffer::from_fn(w, h, |x, y| {
            let v = hash_u32(((idx as u64 + 9) << 40) | ((y as u64) << 16) | (x as u64));
            let wave = (((x / 8 + p * 7) ^ (y / 8 + p * 11)) % 44) as i16;
            let n = ((v % 13) as i16) - 6;
            let r = (120 + wave + ((x * 90 / w) as i16) + n).clamp(10, 250) as u8;
            let g = (140 + ((y * 80 / h) as i16) - wave / 2 + n).clamp(10, 250) as u8;
            let b = (165 - (wave / 2) + (((p * 23) % 70) as i16) + n).clamp(10, 250) as u8;
            Rgb([r, g, b])
        });
        draw_rect(&mut img, 30, 30, w - 60, 76, [18, 24, 38]);
        draw_text(&mut img, 48, 52, 3, &format!("SHOP PHOTO #{idx:04}"), [245, 245, 255]);
        draw_rect(&mut img, 90, 180 + (p % 15) * 16, w - 180, 420, [40, 50, 70]);
        draw_text(&mut img, 120, 340, 3, &format!("FAN DISPATCH BATCH {p:03}"), [255, 215, 100]);
        let mut out = Vec::new();
        JpegEncoder::new_with_quality(&mut out, 74)
            .write_image(img.as_raw(), w, h, image::ExtendedColorType::Rgb8)
            .unwrap();
        (cat, fname, out)
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct ImageCatalogEntry {
    index: usize,
    category: String,
    filename: String,
    raw_bytes: usize,
    stored_bytes: i64,
    stored_sha256: String,
    mime_type: String,
}

fn ensure_1000_images_library(images_dir: &Path) -> Vec<ImageCatalogEntry> {
    let manifest_path = images_dir.join("library_manifest.json");
    if manifest_path.is_file() {
        let existing: Vec<ImageCatalogEntry> = serde_json::from_reader(File::open(&manifest_path).unwrap()).unwrap();
        if existing.len() == 1000 && existing.iter().all(|e| images_dir.join(&e.filename).is_file()) {
            return existing;
        }
    }
    fs::create_dir_all(images_dir).unwrap();

    // Quick calibration on 1 PNG to make sure lossless WebP stored size hits ~50-85 KB
    let mut best_span = 12u8;
    if std::env::var_os("HISAB_10YR_SKIP_CAL").is_none() {
        let cal_dir = tempfile::tempdir().unwrap();
        let cal_paths = DbPaths::from_data_dir(cal_dir.path().to_owned()).unwrap();
        let cal_state = AppState::initialize(cal_dir.path().to_owned()).unwrap();
        drop(cal_state);
        let cal_conn = open_connection(&cal_paths.db_path).unwrap();
        for span in [4u8, 6, 8, 12] {
            let (_, fname, raw) = build_synthetic_image_bytes(span as usize, span);
            let info = store_attachment_bytes(&cal_conn, &cal_paths, &fname, &raw).unwrap();
            println!("CAL span={span} raw={} stored={} mime={}", raw.len(), info.size_bytes, info.mime_type);
            if info.size_bytes >= 50_000 && info.size_bytes <= 85_000 {
                best_span = span;
                break;
            }
            if info.size_bytes > 40_000 {
                best_span = span;
            }
        }
        let (_, jname, jraw) = build_synthetic_image_bytes(900, best_span);
        let jinfo = store_attachment_bytes(&cal_conn, &cal_paths, &jname, &jraw).unwrap();
        println!("CAL jpeg raw={} stored={} mime={}", jraw.len(), jinfo.size_bytes, jinfo.mime_type);
    }

    let tmp_dir = tempfile::tempdir().unwrap();
    let tmp_paths = DbPaths::from_data_dir(tmp_dir.path().to_owned()).unwrap();
    let tmp_state = AppState::initialize(tmp_dir.path().to_owned()).unwrap();
    drop(tmp_state);
    let tmp_conn = open_connection(&tmp_paths.db_path).unwrap();

    let mut entries = Vec::with_capacity(1000);
    let mut raw_total = 0u64;
    let mut stored_total = 0u64;
    let mut seen_sha = BTreeSet::new();
    for idx in 0..1000usize {
        let (cat, fname, bytes) = build_synthetic_image_bytes(idx, best_span);
        fs::write(images_dir.join(&fname), &bytes).unwrap();
        let info = store_attachment_bytes(&tmp_conn, &tmp_paths, &fname, &bytes).unwrap();
        assert!(seen_sha.insert(info.sha256.clone()), "Duplicate image sha at {idx}");
        raw_total += bytes.len() as u64;
        stored_total += info.size_bytes as u64;
        entries.push(ImageCatalogEntry {
            index: idx,
            category: cat.to_string(),
            filename: fname,
            raw_bytes: bytes.len(),
            stored_bytes: info.size_bytes,
            stored_sha256: info.sha256,
            mime_type: info.mime_type,
        });
    }
    assert_eq!(entries.len(), 1000);
    assert_eq!(seen_sha.len(), 1000);
    println!(
        "1000_IMAGES_READY raw_bytes={raw_total} stored_bytes={stored_total} avg_stored={}",
        stored_total / 1000
    );
    serde_json::to_writer_pretty(File::create(&manifest_path).unwrap(), &entries).unwrap();
    entries
}

#[test]
#[ignore = "opt-in 1000-image calibration and generator"]
fn campaign_01_generate_1000_images() {
    let dir = env_path(
        "HISAB_10YR_IMAGES_DIR",
        "/Users/manthanjaiswal/.gemini/antigravity/brain/212d5584-fffa-4967-b045-b8dd256223e6/scratch/qa_1000_images",
    );
    let entries = ensure_1000_images_library(&dir);
    assert_eq!(entries.len(), 1000);
}

// ---------------------------------------------------------------------------
// Shared Attachment Reference-Counting, Concurrency & Orphan Prevention Suite
// ---------------------------------------------------------------------------

fn count_files_recursive(dir: &Path) -> usize {
    if !dir.exists() {
        return 0;
    }
    let mut count = 0usize;
    if let Ok(rd) = fs::read_dir(dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() {
                count += count_files_recursive(&p);
            } else if p.is_file() {
                count += 1;
            }
        }
    }
    count
}

#[test]
#[ignore = "opt-in shared attachment durability and concurrent upload tests"]
fn campaign_03_shared_attachment_durability() {
    let images_dir = env_path(
        "HISAB_10YR_IMAGES_DIR",
        "/Users/manthanjaiswal/.gemini/antigravity/brain/212d5584-fffa-4967-b045-b8dd256223e6/scratch/qa_1000_images",
    );
    let lib = ensure_1000_images_library(&images_dir);
    let sample_png = fs::read(images_dir.join(&lib[0].filename)).unwrap();
    let sample_jpg = fs::read(images_dir.join(&lib[900].filename)).unwrap();

    let tmp = tempfile::tempdir().unwrap();
    let paths = DbPaths::from_data_dir(tmp.path().to_owned()).unwrap();
    let state = AppState::initialize(tmp.path().to_owned()).unwrap();
    drop(state);

    let mut conn = open_connection(&paths.db_path).unwrap();
    conn.execute(
        "UPDATE auth_account SET password_hash = ?1, must_change_password = 1 WHERE username = 'business'",
        [hash_password("InitTemp#1").unwrap()],
    )
    .unwrap();
    let s0 = login(&conn, "business", "InitTemp#1".into()).unwrap();
    change_password(&conn, &s0.token, "InitTemp#1".into(), "987654".into()).unwrap();
    let account_id: String = conn
        .query_row("SELECT id FROM auth_account WHERE username = 'business'", [], |r| r.get(0))
        .unwrap();

    // 1. Duplicate upload deduplication (sequential -> exact same attachment row & blob!)
    let a1 = store_attachment_bytes(&conn, &paths, "dup_receipt.png", &sample_png).unwrap();
    let a2 = store_attachment_bytes(&conn, &paths, "dup_receipt_copy.png", &sample_png).unwrap();
    let _a3 = store_attachment_bytes(&conn, &paths, "photo.jpg", &sample_jpg).unwrap();
    assert_eq!(a1.id, a2.id, "duplicate bytes upload must reuse existing attachment record");
    assert_eq!(a1.sha256, a2.sha256);
    assert_eq!(
        storage::resolve_attachment_path(&conn, &paths, &a1.id).unwrap(),
        storage::resolve_attachment_path(&conn, &paths, &a2.id).unwrap()
    );
    assert_eq!(count_files_recursive(&paths.attachments_dir.join("objects")), 2);

    // 2. Concurrent multi-thread upload race on same image bytes + distinct bytes
    let pool_imgs: Vec<(String, Vec<u8>)> = (0..8usize)
        .map(|i| {
            let b = fs::read(images_dir.join(&lib[i % 3].filename)).unwrap();
            (format!("conc_{i}.bin"), b)
        })
        .collect();
    std::thread::scope(|s| {
        for chunk in pool_imgs.chunks(2) {
            let dbp = paths.db_path.clone();
            let p_clone = paths.clone();
            s.spawn(move || {
                let c = open_connection(&dbp).unwrap();
                for (fname, bytes) in chunk {
                    let info = store_attachment_bytes(&c, &p_clone, fname, bytes).unwrap();
                    let resolved = storage::resolve_attachment_path(&c, &p_clone, &info.id).unwrap();
                    assert!(resolved.is_file(), "concurrent attachment file missing");
                }
            });
        }
    });
    assert_eq!(
        count_files_recursive(&paths.attachments_dir.join("objects")),
        4,
        "sequential lib[0]+lib[900] plus concurrent lib[0..3] (4 unique images total) must keep exactly 4 physical blobs"
    );

    // 3. Shared attachment reference counting across txA, txB, and duplicate row a2 on txC
    let cust = customers::create_customer(
        &mut conn,
        CreateCustomerInput {
            name: "Shared Blob Test Party".into(),
            phone: None,
            business_name: None,
            gst_number: None,
            address: None,
            notes: None,
            opening_balance_paise: None,
            opening_date: None,
        },
    )
    .unwrap();

    let post_sale_on = |c: &mut Connection, date: &str, att: &str, k: &str| {
        engine::post_sale(
            c,
            PostSaleInput {
                customer_id: cust.id.clone(),
                sale_type: "sent".into(),
                items: vec![SaleItemInput {
                    product_id: None,
                    name: "Ceiling Fan".into(),
                    unit: "Pcs".into(),
                    qty_milli: 1000,
                    price_paise: 150_000,
                    discount_paise: 0,
                    tax_bps: 0,
                    hsn_code: "8414".into(),
                    direct_cost_paise: Some(100_000),
                }],
                transportation_cost_paise: 0,
                bill_discount_paise: 0,
                cgst_paise: 0,
                sgst_paise: 0,
                igst_paise: 0,
                paid_amount_paise: 150_000,
                payment_method: Some("cash".into()),
                reference_no: String::new(),
                date: Some(date.into()),
                receipt_attachment_id: Some(att.to_string()),
                idempotency_key: k.to_string(),
                notes: "shared blob durability".into(),
            },
        )
        .unwrap()
    };

    post_sale_on(&mut conn, "2010-05-01", &a1.id, "shared_tx_a_001");
    post_sale_on(&mut conn, "2012-05-01", &a1.id, "shared_tx_b_002");
    post_sale_on(&mut conn, "2014-05-01", &a2.id, "shared_tx_c_003");

    let run_date_cleanup = |c: &mut Connection, cutoff: &str| {
        let p = preview_cleanup(
            c,
            CleanupPreviewRequest {
                operation: "DELETE_RECORDS_BEFORE_DATE".into(),
                customer_id: None,
                cutoff_date: Some(cutoff.into()),
                period_key: None,
                period_label: None,
                start_date: None,
                end_date: None,
                notes: Some("shared blob test".into()),
            },
        )
        .unwrap();
        assert!(p.can_execute, "preview blockers: {:?}", p.blockers);
        execute_cleanup(
            c,
            &paths,
            &account_id,
            CleanupExecuteRequest {
                preview_id: p.preview_id,
                pin: "987654".into(),
                confirmation_phrase: CONFIRMATION_PHRASE.into(),
                acknowledge_backup_copies: true,
            },
        )
        .unwrap()
    };

    // Delete txA (< 2011-01-01): a1 & physical blob stay alive for txB and txC
    run_date_cleanup(&mut conn, "2011-01-01");
    assert!(storage::resolve_attachment_path(&conn, &paths, &a1.id).unwrap().is_file());
    assert!(storage::resolve_attachment_path(&conn, &paths, &a2.id).unwrap().is_file());

    // Delete txB (< 2013-01-01): txC still references a1 -> blob stays alive!
    run_date_cleanup(&mut conn, "2013-01-01");
    assert!(storage::resolve_attachment_path(&conn, &paths, &a1.id).unwrap().is_file());

    // Simulate stale STAGING upload > 25h old whose blob has ZERO committed refs (unique bytes)
    let old_ts = (chrono::Utc::now() - chrono::Duration::hours(30)).to_rfc3339();
    let (_, uname, ubytes) = build_synthetic_image_bytes(777, 12);
    let orphan_staging = store_attachment_bytes(&conn, &paths, &uname, &ubytes).unwrap();
    let orphan_disk = storage::resolve_attachment_path(&conn, &paths, &orphan_staging.id).unwrap();
    assert!(orphan_disk.is_file());
    conn.execute(
        "UPDATE attachments SET status = 'STAGING', created_at = ?1 WHERE id = ?2",
        params![old_ts, orphan_staging.id],
    )
    .unwrap();
    let hk2 = housekeeping::run_automatic_housekeeping(&conn, &paths).unwrap();
    assert_eq!(hk2.stale_staging_attachments_deleted, 1);
    assert!(!orphan_disk.exists(), "expired STAGING blob with 0 refs must be purged");
    assert!(storage::resolve_attachment_path(&conn, &paths, &a1.id).unwrap().is_file());

    // Delete txC (< 2015-01-01): now zero tx/rows reference sample_png -> blob AND thumb are purged!
    let a1_disk = storage::resolve_attachment_path(&conn, &paths, &a1.id).unwrap();
    let a1_thumb: Option<String> = conn
        .query_row("SELECT thumbnail_path FROM attachments WHERE id = ?1", [&a1.id], |r| r.get(0))
        .unwrap();
    run_date_cleanup(&mut conn, "2015-01-01");
    assert!(!a1_disk.exists(), "once last referencing tx is deleted, physical blob must be purged");
    if let Some(tp) = a1_thumb {
        assert!(!paths.attachments_dir.join(tp).exists(), "thumbnail must also be purged");
    }

    assert!(storage::reconcile_attachments(&conn, &paths).unwrap().is_empty());
    println!("SHARED_ATTACHMENT_DURABILITY_OK");
}

// ---------------------------------------------------------------------------
// 10-Year Adaptive Simulation (1M -> 3M Cumulative Records, Oracle & Archives)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct OracleTotals {
    accounts: BTreeMap<String, (i64, i64)>, // account_id -> (debit, credit)
    party_dues: BTreeMap<String, i64>,
    net_sales_rev: i64,
    net_freight: i64,
    net_adj_income: i64,
    net_direct_cost: i64,
    net_products_received: i64,
    net_opex: i64,
    net_payroll: i64,
}

impl OracleTotals {
    fn post(&mut self, account_id: &str, debit: i64, credit: i64) {
        let e = self.accounts.entry(account_id.to_string()).or_insert((0, 0));
        e.0 += debit;
        e.1 += credit;
    }

    fn cash_acc(method: &str) -> &'static str {
        cash_or_bank_account(Some(method))
    }

    fn debit_net(&self, acc: &str) -> i64 {
        let (d, c) = self.accounts.get(acc).copied().unwrap_or((0, 0));
        d - c
    }

    fn credit_net(&self, acc: &str) -> i64 {
        let (d, c) = self.accounts.get(acc).copied().unwrap_or((0, 0));
        c - d
    }

    fn check_all(&self, conn: &Connection, tag: &str) {
        verify_db_integrity(conn).unwrap_or_else(|e| panic!("[{tag}] integrity failed: {e}"));
        verify_foreign_keys(conn).unwrap_or_else(|e| panic!("[{tag}] FK check failed: {e}"));
        let mismatches = hisab_desktop_lib::services::health::count_balance_mismatches(conn).unwrap();
        assert_eq!(mismatches, 0, "[{tag}] balance mismatches={mismatches}");

        let tb = get_trial_balance(conn, None).unwrap();
        assert!(
            tb.is_balanced,
            "[{}] trial balance out of balance! dr={} cr={}",
            tag, tb.total_debit_paise, tb.total_credit_paise
        );

        let mut oracle_total_dr = 0i64;
        let mut oracle_total_cr = 0i64;
        let mut db_map = BTreeMap::new();
        for r in &tb.rows {
            db_map.insert(r.account_id.clone(), (r.debit_paise, r.credit_paise));
        }
        for (acc, &(od, oc)) in &self.accounts {
            let net = od - oc;
            if net > 0 {
                oracle_total_dr += net;
            } else if net < 0 {
                oracle_total_cr += -net;
            }
            let (dd, dc) = db_map.get(acc).copied().unwrap_or((0, 0));
            assert_eq!(
                (dd, dc),
                (od, oc),
                "[{tag}] GL drift on {acc}: db=({dd},{dc}) oracle=({od},{oc})"
            );
        }
        for (acc, &(dd, dc)) in &db_map {
            if !self.accounts.contains_key(acc) {
                assert_eq!(
                    (dd, dc),
                    (0, 0),
                    "[{tag}] unexpected non-zero DB account {acc}: ({dd},{dc})"
                );
            }
        }
        assert_eq!(tb.total_debit_paise, oracle_total_dr, "[{tag}] total debit drift");
        assert_eq!(tb.total_credit_paise, oracle_total_cr, "[{tag}] total credit drift");

        // Verify active customer current_due_paise vs oracle
        let mut stmt = conn.prepare("SELECT id, current_due_paise FROM customers").unwrap();
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(rows.len(), self.party_dues.len(), "[{tag}] party count mismatch");
        for (cid, db_due) in rows {
            let odue = *self.party_dues.get(&cid).unwrap_or_else(|| panic!("[{tag}] missing party {cid} in oracle"));
            assert_eq!(db_due, odue, "[{tag}] party {cid} due drift: db={db_due} oracle={odue}");
        }

        // Verify overall P&L and Cash Flow vs GL oracle
        let pnl = get_profit_and_loss(conn, None, None).unwrap();
        assert_eq!(pnl.sales_revenue_paise, self.credit_net(ACC_SALES), "[{tag}] P&L sales drift");
        assert_eq!(pnl.freight_recovered_paise, self.credit_net(ACC_FREIGHT_RECOVERED), "[{tag}] P&L freight drift");
        assert_eq!(pnl.adjustments_income_paise, self.credit_net(ACC_ADJ_INCOME), "[{tag}] P&L adj drift");
        assert_eq!(pnl.recorded_direct_cost_paise, self.net_direct_cost, "[{tag}] P&L direct cost drift");
        assert_eq!(pnl.payroll_expenses_paise, self.debit_net(ACC_DIRECT_LABOUR), "[{tag}] P&L payroll drift");
        let gl_opex: i64 = [
            ACC_OPEX_TRANSPORT,
            ACC_OPEX_ELECTRICITY,
            ACC_OPEX_RENT,
            ACC_OPEX_OFFICE,
            ACC_OPEX_MAINTENANCE,
            ACC_OPEX_FUEL,
            ACC_OPEX_TELECOM,
            ACC_OPEX_OTHER,
        ]
        .iter()
        .map(|a| self.debit_net(a))
        .sum();
        assert_eq!(pnl.operating_expenses_paise, gl_opex, "[{tag}] P&L opex drift");
        assert_eq!(gl_opex, self.net_opex, "[{tag}] opex GL vs tracker drift");

        let cf = get_cash_flow(conn, None, None).unwrap();
        let gl_cash_net = self.debit_net(ACC_CASH) + self.debit_net(ACC_BANK);
        assert_eq!(cf.net_cash_flow_paise, gl_cash_net, "[{tag}] cash flow net drift");
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct WorkerOracle {
    id: String,
    wage_type: String,
    salary_paise: i64,
    legal_hold: bool,
    opening: i64,
    earned: i64,
    cash_paid: i64,
    advances_given: i64,
}

impl WorkerOracle {
    fn totals(&self) -> (i64, i64, i64, i64) {
        // (earned, cash_plus_adv, adv_avail, wages_due)
        let outflow = self.cash_paid + self.advances_given;
        let net = self.opening + self.earned - outflow;
        (self.earned, outflow, (-net).max(0), net.max(0))
    }

    fn apply_gl_delta(&self, before: (i64, i64, i64, i64), method: Option<&str>, oracle: &mut OracleTotals) {
        let after = self.totals();
        let d_earned = after.0 - before.0;
        let d_cash = after.1 - before.1;
        let d_adv = after.2 - before.2;
        let d_due = after.3 - before.3;
        let mut count = 0;
        if d_earned != 0 {
            count += 1;
        }
        if d_adv != 0 {
            count += 1;
        }
        if d_due != 0 {
            count += 1;
        }
        if d_cash != 0 {
            count += 1;
        }
        if count < 2 {
            return;
        }
        if d_earned > 0 {
            oracle.post(ACC_DIRECT_LABOUR, d_earned, 0);
            oracle.net_payroll += d_earned;
        } else if d_earned < 0 {
            oracle.post(ACC_DIRECT_LABOUR, 0, -d_earned);
            oracle.net_payroll += d_earned;
        }
        if d_adv > 0 {
            oracle.post(ACC_STAFF_ADVANCE, d_adv, 0);
        } else if d_adv < 0 {
            oracle.post(ACC_STAFF_ADVANCE, 0, -d_adv);
        }
        if d_due > 0 {
            oracle.post(ACC_WAGES_PAYABLE, 0, d_due);
        } else if d_due < 0 {
            oracle.post(ACC_WAGES_PAYABLE, -d_due, 0);
        }
        if d_cash != 0 {
            let ca = OracleTotals::cash_acc(method.unwrap_or("cash"));
            if d_cash > 0 {
                oracle.post(ca, 0, d_cash);
            } else {
                oracle.post(ca, -d_cash, 0);
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CampaignState {
    completed_years: u32,
    rng_state: u64,
    party_ids: Vec<String>,
    legal_hold_party_ids: Vec<String>,
    product_ids: Vec<String>,
    att_ids: Vec<String>,
    workers: Vec<WorkerOracle>,
    oracle: OracleTotals,
    cumulative_created_ops: u64,
    cumulative_deleted_ops: u64,
    current_scale_pct: u32,
    op_seq: u64,
    year_reports: Vec<YearReport>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct YearReport {
    year_index: u32,
    fy_label: String,
    scale_pct: u32,
    new_ops_created: u64,
    cumulative_created_ops: u64,
    cleanup_operation: String,
    deleted_ops_in_year: u64,
    cumulative_deleted_ops: u64,
    remaining_db_ops: i64,
    unique_attachment_blobs: usize,
    db_bytes: u64,
    wal_bytes: u64,
    objects_bytes: u64,
    thumbs_bytes: u64,
    local_backup_bytes: u64,
    compressed_tar_gz_bytes: u64,
    encrypted_archive_bytes: u64,
    archive_path: String,
    archive_sha256: String,
    vacuum_ran: bool,
    vacuum_reclaimed_bytes: u64,
    restore_verified: bool,
    rss_kb: u64,
    sim_seconds: f64,
    cleanup_seconds: f64,
    backup_encrypt_seconds: f64,
    bench_dashboard_ms: f64,
    bench_customers_ms: f64,
    bench_transactions_ms: f64,
    bench_pnl_ms: f64,
    bench_tb_ms: f64,
    bench_xlsx_ms: f64,
    bench_pdf_ms: f64,
}

fn lcg_next(state: &mut u64) -> u64 {
    *state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    *state
}

fn current_rss_kb() -> u64 {
    let pid = std::process::id().to_string();
    if let Ok(out) = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &pid])
        .output()
    {
        if out.status.success() {
            return String::from_utf8_lossy(&out.stdout)
                .trim()
                .parse::<u64>()
                .unwrap_or(0);
        }
    }
    0
}

fn db_operational_counts(conn: &Connection) -> i64 {
    let tables = [
        "transactions",
        "expenses",
        "invoices",
        "labour_attendance",
        "labour_payments",
        "labour_advance_entries",
    ];
    let mut sum = 0i64;
    for t in tables {
        let n: i64 = conn
            .query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get(0))
            .unwrap_or(0);
        sum += n;
    }
    sum
}

#[derive(Clone)]
struct ReversalRecord {
    tx_id: String,
    customer_id: String,
    sale_type: String,
    grand_total: i64,
    paid: i64,
    method: Option<String>,
    net_subtotal: i64,
    transport: i64,
    cgst: i64,
    sgst: i64,
    igst: i64,
    direct_cost: i64,
}

#[test]
#[ignore = "opt-in 10-year adaptive 1M-3M durability campaign"]
fn campaign_02_ten_year_adaptive() {
    let workspace = env_path(
        "HISAB_10YR_WORKSPACE",
        "/Users/manthanjaiswal/.gemini/antigravity/brain/212d5584-fffa-4967-b045-b8dd256223e6/scratch/hisab_10yr_workspace",
    );
    let checkpoints = env_path(
        "HISAB_10YR_CHECKPOINTS",
        "/Users/manthanjaiswal/.gemini/antigravity/brain/212d5584-fffa-4967-b045-b8dd256223e6/scratch/hisab_10yr_checkpoints",
    );
    let images_dir = env_path(
        "HISAB_10YR_IMAGES_DIR",
        "/Users/manthanjaiswal/.gemini/antigravity/brain/212d5584-fffa-4967-b045-b8dd256223e6/scratch/qa_1000_images",
    );
    let max_year: u32 = std::env::var("HISAB_10YR_MAX_YEAR")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(10)
        .clamp(1, 10);
    let base_ops_per_year: u64 = std::env::var("HISAB_10YR_OPS_PER_YEAR")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(300_000);
    let recovery_pass = std::env::var("HISAB_10YR_PASS")
        .unwrap_or_else(|_| "Hisab10Yr!QA2026#".to_string());
    let pin = "987654";

    fs::create_dir_all(&workspace).unwrap();
    fs::create_dir_all(&checkpoints).unwrap();
    let lib = ensure_1000_images_library(&images_dir);
    assert_eq!(lib.len(), 1000);

    let checkpoint_path = checkpoints.join("checkpoint_state.json");
    let state_app = AppState::initialize(workspace.clone()).unwrap();
    let paths = state_app.paths.clone();
    drop(state_app);

    let mut conn = open_connection(&paths.db_path).unwrap();
    let mut cstate: CampaignState = if checkpoint_path.is_file() {
        login(&conn, "business", pin.into()).unwrap();
        serde_json::from_reader(File::open(&checkpoint_path).unwrap()).unwrap()
    } else {
        conn.execute(
            "UPDATE auth_account SET password_hash = ?1, must_change_password = 1 WHERE username = 'business'",
            [hash_password("InitTemp#1").unwrap()],
        )
        .unwrap();
        let s0 = login(&conn, "business", "InitTemp#1".into()).unwrap();
        change_password(&conn, &s0.token, "InitTemp#1".into(), pin.into()).unwrap();
        login(&conn, "business", pin.into()).unwrap();

        conn.execute(
            "UPDATE business_profile
             SET name = 'Hisab 10-Year Adaptive Fans Pvt Ltd',
                 gst_registration_type = 'REGULAR_ITC',
                 gst_number = '36AABCH1234A1Z5',
                 address = 'Plot 42, Industrial Estate, Hyderabad',
                 phone = '9849012345',
                 updated_at = ?1
             WHERE id = 1",
            [chrono::Utc::now().to_rfc3339()],
        )
        .unwrap();

        let mut rng = SEED;
        let mut oracle = OracleTotals::default();

        // Seed 10 fan products
        let mut product_ids = Vec::with_capacity(10);
        let fan_names = [
            "AeroCool 1200mm BLDC Ceiling Fan",
            "StormWind High-Speed Ceiling Fan",
            "BreezeLite Pedestal 400mm Fan",
            "TurboVent 300mm Exhaust Fan",
            "SilentAir Wall Mount 400mm Fan",
            "TitanFlow 1400mm Heavy Duty Fan",
            "EcoSpin 900mm Cabin Fan",
            "GaleForce Commercial Drum Fan",
            "DewDrop Copper Winding 1200mm Fan",
            "SmartRemote BLDC 1200mm Designer Fan",
        ];
        for (i, fname) in fan_names.iter().enumerate() {
            let p = product_catalog::upsert_product(
                &mut conn,
                UpsertProductCatalogInput {
                    id: None,
                    name: (*fname).into(),
                    unit: Some("Pcs".into()),
                    default_sell_price_paise: Some(180_000 + (i as i64) * 25_000),
                    default_direct_cost_paise: Some(Some(125_000 + (i as i64) * 18_000)),
                    hsn_code: Some("841451".into()),
                    default_gst_bps: Some(1800),
                    is_active: Some(true),
                },
            )
            .unwrap();
            product_ids.push(p.id);
        }

        // Seed 500 parties (customers + suppliers, 20% opening balances, 2 on legal hold)
        let mut party_ids = Vec::with_capacity(NUM_PARTIES);
        let mut legal_hold_party_ids = Vec::new();
        for i in 0..NUM_PARTIES {
            let is_supplier = i >= 350;
            let op_bal = if i % 5 == 0 {
                let amt = 250_000 + ((lcg_next(&mut rng) % 40) as i64) * 25_000;
                Some(if is_supplier { -amt } else { amt })
            } else {
                None
            };
            let cust = customers::create_customer(
                &mut conn,
                CreateCustomerInput {
                    name: if is_supplier {
                        format!("Fan Supplier {i:03}")
                    } else {
                        format!("Fan Dealer {i:03}")
                    },
                    phone: Some(format!("98{:08}", 10_000_000 + i)),
                    business_name: Some(format!("Enterprise {i:03}")),
                    gst_number: None,
                    address: Some("Telangana, India".into()),
                    notes: Some("10-year synthetic party".into()),
                    opening_balance_paise: op_bal,
                    opening_date: Some("2009-04-01".into()),
                },
            )
            .unwrap();
            let ob = op_bal.unwrap_or(0);
            oracle.party_dues.insert(cust.id.clone(), ob);
            if ob > 0 {
                oracle.post(ACC_AR, ob, 0);
                oracle.post(ACC_OPENING_EQUITY, 0, ob);
            } else if ob < 0 {
                oracle.post(ACC_OPENING_EQUITY, -ob, 0);
                oracle.post(ACC_AR, 0, -ob);
            }
            if i < 2 {
                toggle_customer_legal_hold(&mut conn, &cust.id, true, "QA legal hold check").unwrap();
                legal_hold_party_ids.push(cust.id.clone());
            }
            party_ids.push(cust.id);
        }

        // Store the 1,000 unique synthetic images once into CAS
        let mut att_ids = Vec::with_capacity(1000);
        for entry in &lib {
            let raw = fs::read(images_dir.join(&entry.filename)).unwrap();
            let stored = store_attachment_bytes(&conn, &paths, &entry.filename, &raw).unwrap();
            assert_eq!(stored.sha256, entry.stored_sha256);
            att_ids.push(stored.id);
        }
        // Mark seeded library committed via dummy initial upload status check (or keep COMMITTED when attached)
        conn.execute("UPDATE attachments SET status = 'COMMITTED'", []).unwrap();
        assert_eq!(count_files_recursive(&paths.attachments_dir.join("objects")), 1000);

        // Seed 24 active workers (mix of DAILY and MONTHLY, worker #0 on legal hold)
        let mut workers = Vec::with_capacity(NUM_WORKERS);
        for w in 0..NUM_WORKERS {
            let wage_type = if w < 18 { "DAILY" } else { "MONTHLY" };
            let salary = if wage_type == "DAILY" {
                55_000 + (w as i64 % 5) * 5_000
            } else {
                1_800_000 + ((w - 18) as i64) * 200_000
            };
            let wid = labour::create_labour_staff(
                &mut conn,
                CreateLabourInput {
                    name: format!("Factory Worker {w:02}"),
                    role: Some(if wage_type == "DAILY" { "Assembler" } else { "Supervisor" }.into()),
                    phone: Some(format!("97{:08}", 50_000_000 + w)),
                    wage_type: Some(wage_type.into()),
                    salary_paise: salary,
                    notes: Some("10-year payroll worker".into()),
                },
            )
            .unwrap();
            let lh = w == 0;
            if lh {
                toggle_worker_legal_hold(&mut conn, &wid, true, "QA worker hold").unwrap();
            }
            workers.push(WorkerOracle {
                id: wid,
                wage_type: wage_type.into(),
                salary_paise: salary,
                legal_hold: lh,
                opening: 0,
                earned: 0,
                cash_paid: 0,
                advances_given: 0,
            });
        }

        oracle.check_all(&conn, "year_0_seed");

        CampaignState {
            completed_years: 0,
            rng_state: rng,
            party_ids,
            legal_hold_party_ids,
            product_ids,
            att_ids,
            workers,
            oracle,
            cumulative_created_ops: 0,
            cumulative_deleted_ops: 0,
            current_scale_pct: 100,
            op_seq: 1,
            year_reports: Vec::new(),
        }
    };

    let account_id: String = conn
        .query_row("SELECT id FROM auth_account WHERE username = 'business'", [], |r| r.get(0))
        .unwrap();

    let product_names = [
        "AeroCool 1200mm BLDC Ceiling Fan",
        "StormWind High-Speed Ceiling Fan",
        "BreezeLite Pedestal 400mm Fan",
        "TurboVent 300mm Exhaust Fan",
        "SilentAir Wall Mount 400mm Fan",
        "TitanFlow 1400mm Heavy Duty Fan",
        "EcoSpin 900mm Cabin Fan",
        "GaleForce Commercial Drum Fan",
        "DewDrop Copper Winding 1200mm Fan",
        "SmartRemote BLDC 1200mm Designer Fan",
    ];
    let opex_cats = [
        "TRANSPORT",
        "ELECTRICITY",
        "RENT",
        "OFFICE",
        "MAINTENANCE",
        "FUEL",
        "TELEPHONE",
        "OTHER",
    ];
    let methods = ["cash", "upi", "bank", "cheque", "other"];

    for year in (cstate.completed_years + 1)..=max_year {
        let fy_start_year = 2008 + year as i32; // y=1 => 2009-04-01 .. 2010-03-31
        let fy_label = format!("FY {fy_start_year}-{:02}", (fy_start_year + 1) % 100);
        let h1_start = NaiveDate::from_ymd_opt(fy_start_year, 4, 1).unwrap();
        let h1_cutoff = format!("{fy_start_year}-10-01");
        let h1_end_str = format!("{fy_start_year}-09-30");
        let h1_start_str = format!("{fy_start_year}-04-01");

        let scale = cstate.current_scale_pct.clamp(25, 100);
        let target_year_ops = (base_ops_per_year * scale as u64) / 100;
        let sim_t0 = Instant::now();

        // Yearly composition summing to target_year_ops:
        // Payroll attendance: 24 workers * 300 days = 7,200 (or scaled months/days)
        // Payroll payments: 24 workers * 12 months = 288
        // Payroll advances: 1,152 (50% in H1, 50% in H2)
        // Invoices: 1,000 (500 in H1, 500 in H2)
        // Expenses: ~15% of remaining
        // Transactions: ~85% of remaining
        let payroll_days = ((300 * scale) / 100).max(120) as i64;
        let att_ops = payroll_days as u64 * NUM_WORKERS as u64;
        let pay_ops = (NUM_WORKERS as u64) * 12;
        let adv_ops = ((1152 * scale as u64) / 100).max(240);
        let inv_ops = ((1000 * scale as u64) / 100).max(200);
        let fixed_ops = att_ops + pay_ops + adv_ops + inv_ops;
        let rem_ops = target_year_ops.saturating_sub(fixed_ops);
        let exp_ops = (rem_ops * 15) / 100;
        let tx_ops = rem_ops - exp_ops;

        let mut year_created = 0u64;
        let mut reversibles: Vec<ReversalRecord> = Vec::with_capacity(4096);
        let mut h1_inv_candidates: Vec<(String, String, bool)> = Vec::with_capacity(inv_ops as usize);
        let mut h2_inv_candidates: Vec<(String, String, bool)> = Vec::with_capacity(inv_ops as usize);
        let mut unpaid_expenses: Vec<(String, i64, String, String)> = Vec::with_capacity(2048);

        // 1. Transactions in chunks of 4,000 inside single SQLite transactions
        let half_tx = tx_ops / 2;
        let chunk_size = 4000u64;
        let mut i_tx = 0u64;
        while i_tx < tx_ops {
            let chunk_end = (i_tx + chunk_size).min(tx_ops);
            let sql_tx = conn.transaction().unwrap();
            for t in i_tx..chunk_end {
                let in_h1 = t < half_tx;
                let day_off = if in_h1 {
                    (lcg_next(&mut cstate.rng_state) % 183) as u64 // Apr 1 .. Sep 30
                } else {
                    183 + (lcg_next(&mut cstate.rng_state) % 182) as u64 // Oct 1 .. Mar 31
                };
                let d_str = h1_start.checked_add_days(Days::new(day_off)).unwrap().format("%Y-%m-%d").to_string();
                let seq = cstate.op_seq;
                cstate.op_seq += 1;

                // Protect legal-hold parties in ~1% or round-robin all parties
                let party_idx = (lcg_next(&mut cstate.rng_state) as usize) % cstate.party_ids.len();
                let cust_id = &cstate.party_ids[party_idx];
                let prod_idx = (seq as usize) % 10;
                let method = methods[(seq as usize) % methods.len()];
                let att_opt = if seq % 2 == 0 {
                    Some(cstate.att_ids[(seq as usize / 2) % cstate.att_ids.len()].clone())
                } else {
                    None
                };

                let bucket = seq % 100;
                if bucket < 42 {
                    // Sale (sent)
                    let qty_milli = (1 + (seq % 5) as i64) * 1000;
                    let price = 160_000 + (prod_idx as i64) * 20_000 + (seq % 13) as i64 * 1_000;
                    let dc = 115_000 + (prod_idx as i64) * 15_000;
                    let net_sub = (qty_milli * price) / 1000;
                    let transport = if seq % 4 == 0 { 5_000 } else { 0 };
                    let (cgst, sgst, igst) = if !in_h1 && seq % 20 == 0 {
                        let tax = (net_sub * 9) / 100;
                        (tax, tax, 0)
                    } else {
                        (0, 0, 0)
                    };
                    let grand = net_sub + transport + cgst + sgst + igst;
                    let paid = if seq % 3 == 0 { grand } else if seq % 3 == 1 { grand / 2 } else { 0 };
                    let pm = if paid > 0 { Some(method.to_string()) } else { None };
                    let res = engine::post_sale_in_tx(
                        &sql_tx,
                        PostSaleInput {
                            customer_id: cust_id.clone(),
                            sale_type: "sent".into(),
                            items: vec![SaleItemInput {
                                product_id: Some(cstate.product_ids[prod_idx].clone()),
                                name: product_names[prod_idx].into(),
                                unit: "Pcs".into(),
                                qty_milli,
                                price_paise: price,
                                discount_paise: 0,
                                tax_bps: 0,
                                hsn_code: "841451".into(),
                                direct_cost_paise: Some(dc),
                            }],
                            transportation_cost_paise: transport,
                            bill_discount_paise: 0,
                            cgst_paise: cgst,
                            sgst_paise: sgst,
                            igst_paise: igst,
                            paid_amount_paise: paid,
                            payment_method: pm.clone(),
                            reference_no: format!("REF{seq}"),
                            date: Some(d_str.clone()),
                            receipt_attachment_id: att_opt,
                            idempotency_key: format!("yr{year}_tx_{seq}"),
                            notes: "10yr sale".into(),
                        },
                    )
                    .unwrap();
                    let delta = grand - paid;
                    *cstate.oracle.party_dues.get_mut(cust_id).unwrap() += delta;
                    if paid > 0 {
                        cstate.oracle.post(OracleTotals::cash_acc(method), paid, 0);
                    }
                    if delta > 0 {
                        cstate.oracle.post(ACC_AR, delta, 0);
                    }
                    cstate.oracle.post(ACC_SALES, 0, net_sub);
                    cstate.oracle.net_sales_rev += net_sub;
                    cstate.oracle.net_direct_cost += res.total_direct_cost_paise;
                    if transport > 0 {
                        cstate.oracle.post(ACC_FREIGHT_RECOVERED, 0, transport);
                        cstate.oracle.net_freight += transport;
                    }
                    if cgst > 0 {
                        cstate.oracle.post(ACC_OUTPUT_CGST, 0, cgst);
                    }
                    if sgst > 0 {
                        cstate.oracle.post(ACC_OUTPUT_SGST, 0, sgst);
                    }
                    if igst > 0 {
                        cstate.oracle.post(ACC_OUTPUT_IGST, 0, igst);
                    }
                    if seq % 25 != 0 {
                        if in_h1 && h1_inv_candidates.len() < (inv_ops as usize / 2) && seq % 7 == 0 {
                            h1_inv_candidates.push((res.tx_id.clone(), d_str.clone(), false));
                        } else if !in_h1 && h2_inv_candidates.len() < (inv_ops as usize - inv_ops as usize / 2) && seq % 7 == 0 {
                            h2_inv_candidates.push((res.tx_id.clone(), d_str.clone(), cgst > 0));
                        }
                    } else if reversibles.len() < 4000 {
                        reversibles.push(ReversalRecord {
                            tx_id: res.tx_id,
                            customer_id: cust_id.clone(),
                            sale_type: "sent".into(),
                            grand_total: grand,
                            paid,
                            method: pm,
                            net_subtotal: net_sub,
                            transport,
                            cgst,
                            sgst,
                            igst,
                            direct_cost: res.total_direct_cost_paise,
                        });
                    }
                } else if bucket < 60 {
                    // Purchase (received)
                    let qty_milli = (1 + (seq % 4) as i64) * 1000;
                    let price = 110_000 + (prod_idx as i64) * 14_000 + (seq % 11) as i64 * 1_000;
                    let grand = (qty_milli * price) / 1000;
                    let paid = if seq % 3 == 0 { grand } else { 0 };
                    let pm = if paid > 0 { Some(method.to_string()) } else { None };
                    let res = engine::post_sale_in_tx(
                        &sql_tx,
                        PostSaleInput {
                            customer_id: cust_id.clone(),
                            sale_type: "received".into(),
                            items: vec![SaleItemInput {
                                product_id: Some(cstate.product_ids[prod_idx].clone()),
                                name: product_names[prod_idx].into(),
                                unit: "Pcs".into(),
                                qty_milli,
                                price_paise: price,
                                discount_paise: 0,
                                tax_bps: 0,
                                hsn_code: "841451".into(),
                                direct_cost_paise: None,
                            }],
                            transportation_cost_paise: 0,
                            bill_discount_paise: 0,
                            cgst_paise: 0,
                            sgst_paise: 0,
                            igst_paise: 0,
                            paid_amount_paise: paid,
                            payment_method: pm.clone(),
                            reference_no: format!("PUR{seq}"),
                            date: Some(d_str.clone()),
                            receipt_attachment_id: att_opt,
                            idempotency_key: format!("yr{year}_tx_{seq}"),
                            notes: "10yr purchase".into(),
                        },
                    )
                    .unwrap();
                    let delta = grand - paid;
                    *cstate.oracle.party_dues.get_mut(cust_id).unwrap() -= delta;
                    cstate.oracle.post(ACC_PRODUCTS_RECEIVED, grand, 0);
                    cstate.oracle.net_products_received += grand;
                    if paid > 0 {
                        cstate.oracle.post(OracleTotals::cash_acc(method), 0, paid);
                    }
                    if delta > 0 {
                        cstate.oracle.post(ACC_AR, 0, delta);
                    }
                    if seq % 25 == 0 && reversibles.len() < 4000 {
                        reversibles.push(ReversalRecord {
                            tx_id: res.tx_id,
                            customer_id: cust_id.clone(),
                            sale_type: "received".into(),
                            grand_total: grand,
                            paid,
                            method: pm,
                            net_subtotal: grand,
                            transport: 0,
                            cgst: 0,
                            sgst: 0,
                            igst: 0,
                            direct_cost: 0,
                        });
                    }
                } else if bucket < 96 {
                    // Payment (received or paid)
                    let ptype = if seq % 3 == 2 { "paid" } else { "received" };
                    let amt = 50_000 + (seq % 197) as i64 * 1_000;
                    ledger::create_payment_in_tx(
                        &sql_tx,
                        CreatePaymentInput {
                            customer_id: cust_id.clone(),
                            payment_type: ptype.into(),
                            payment_method: method.into(),
                            amount_paise: amt,
                            reference_no: format!("PAY{seq}"),
                            date: Some(d_str),
                            notes: Some("10yr payment".into()),
                            receipt_attachment_id: att_opt,
                            idempotency_key: format!("yr{year}_pay_{seq}"),
                            allow_duplicate: true,
                        },
                    )
                    .unwrap();
                    let cash_acc = OracleTotals::cash_acc(method);
                    if ptype == "received" {
                        *cstate.oracle.party_dues.get_mut(cust_id).unwrap() -= amt;
                        cstate.oracle.post(cash_acc, amt, 0);
                        cstate.oracle.post(ACC_AR, 0, amt);
                    } else {
                        *cstate.oracle.party_dues.get_mut(cust_id).unwrap() += amt;
                        cstate.oracle.post(ACC_AR, amt, 0);
                        cstate.oracle.post(cash_acc, 0, amt);
                    }
                } else if bucket < 98 {
                    // Adjustment
                    let dir = if seq % 2 == 0 { "receivable" } else { "payable" };
                    let amt = 10_000 + (seq % 23) as i64 * 500;
                    engine::create_adjustment_in_tx(
                        &sql_tx,
                        CreateAdjustmentInput {
                            customer_id: cust_id.clone(),
                            direction: dir.into(),
                            amount_paise: amt,
                            date: Some(d_str),
                            notes: "10yr adjustment".into(),
                            receipt_attachment_id: None,
                            idempotency_key: format!("yr{year}_adj_{seq}"),
                        },
                    )
                    .unwrap();
                    if dir == "receivable" {
                        *cstate.oracle.party_dues.get_mut(cust_id).unwrap() += amt;
                        cstate.oracle.post(ACC_AR, amt, 0);
                        cstate.oracle.post(ACC_ADJ_INCOME, 0, amt);
                        cstate.oracle.net_adj_income += amt;
                    } else {
                        *cstate.oracle.party_dues.get_mut(cust_id).unwrap() -= amt;
                        cstate.oracle.post(ACC_ADJ_INCOME, amt, 0);
                        cstate.oracle.post(ACC_AR, 0, amt);
                        cstate.oracle.net_adj_income -= amt;
                    }
                } else if let Some(rev) = reversibles.pop() {
                    // Reversal of a prior transaction
                    engine::reverse_transaction_in_tx(
                        &sql_tx,
                        ReverseTransactionInput {
                            original_tx_id: rev.tx_id.clone(),
                            reason: "10yr return/correction".into(),
                            date: Some(d_str),
                            idempotency_key: format!("yr{year}_rev_{seq}"),
                        },
                    )
                    .unwrap();
                    let delta = rev.grand_total - rev.paid;
                    if rev.sale_type == "sent" {
                        *cstate.oracle.party_dues.get_mut(&rev.customer_id).unwrap() -= delta;
                        if rev.paid > 0 {
                            let ca = OracleTotals::cash_acc(rev.method.as_deref().unwrap_or("cash"));
                            cstate.oracle.post(ca, 0, rev.paid);
                        }
                        if delta > 0 {
                            cstate.oracle.post(ACC_AR, 0, delta);
                        }
                        cstate.oracle.post(ACC_SALES, rev.net_subtotal, 0);
                        cstate.oracle.net_sales_rev -= rev.net_subtotal;
                        cstate.oracle.net_direct_cost -= rev.direct_cost;
                        if rev.transport > 0 {
                            cstate.oracle.post(ACC_FREIGHT_RECOVERED, rev.transport, 0);
                            cstate.oracle.net_freight -= rev.transport;
                        }
                        if rev.cgst > 0 {
                            cstate.oracle.post(ACC_OUTPUT_CGST, rev.cgst, 0);
                        }
                        if rev.sgst > 0 {
                            cstate.oracle.post(ACC_OUTPUT_SGST, rev.sgst, 0);
                        }
                        if rev.igst > 0 {
                            cstate.oracle.post(ACC_OUTPUT_IGST, rev.igst, 0);
                        }
                    } else {
                        *cstate.oracle.party_dues.get_mut(&rev.customer_id).unwrap() += delta;
                        cstate.oracle.post(ACC_PRODUCTS_RECEIVED, 0, rev.grand_total);
                        cstate.oracle.net_products_received -= rev.grand_total;
                        if rev.paid > 0 {
                            let ca = OracleTotals::cash_acc(rev.method.as_deref().unwrap_or("cash"));
                            cstate.oracle.post(ca, rev.paid, 0);
                        }
                        if delta > 0 {
                            cstate.oracle.post(ACC_AR, delta, 0);
                        }
                    }
                } else {
                    // Fallback payment if reversibles empty
                    let amt = 45_000 + (seq % 101) as i64 * 500;
                    ledger::create_payment_in_tx(
                        &sql_tx,
                        CreatePaymentInput {
                            customer_id: cust_id.clone(),
                            payment_type: "received".into(),
                            payment_method: method.into(),
                            amount_paise: amt,
                            reference_no: format!("FPAY{seq}"),
                            date: Some(d_str),
                            notes: Some("10yr fallback payment".into()),
                            receipt_attachment_id: att_opt,
                            idempotency_key: format!("yr{year}_fpay_{seq}"),
                            allow_duplicate: true,
                        },
                    )
                    .unwrap();
                    *cstate.oracle.party_dues.get_mut(cust_id).unwrap() -= amt;
                    cstate.oracle.post(OracleTotals::cash_acc(method), amt, 0);
                    cstate.oracle.post(ACC_AR, 0, amt);
                }
                year_created += 1;
            }
            sql_tx.commit().unwrap();
            i_tx = chunk_end;
        }

        // 2. Expenses (paid + unpaid + delayed settle)
        let half_exp = exp_ops / 2;
        let mut i_exp = 0u64;
        while i_exp < exp_ops {
            let chunk_end = (i_exp + chunk_size).min(exp_ops);
            let sql_tx = conn.transaction().unwrap();
            for e in i_exp..chunk_end {
                let in_h1 = e < half_exp;
                let day_off = if in_h1 {
                    (lcg_next(&mut cstate.rng_state) % 183) as u64
                } else {
                    183 + (lcg_next(&mut cstate.rng_state) % 182) as u64
                };
                let d_str = h1_start.checked_add_days(Days::new(day_off)).unwrap().format("%Y-%m-%d").to_string();
                let seq = cstate.op_seq;
                cstate.op_seq += 1;
                let cat = opex_cats[(seq as usize) % opex_cats.len()];
                let method = methods[(seq as usize) % methods.len()];
                let amt = 25_000 + (seq % 150) as i64 * 1_000;
                let is_paid = seq % 5 != 0;
                let att_opt = if seq % 2 == 0 {
                    Some(cstate.att_ids[(seq as usize) % cstate.att_ids.len()].clone())
                } else {
                    None
                };
                let rec = expenses::create_expense_in_tx(
                    &sql_tx,
                    CreateExpenseInput {
                        expense_date: Some(d_str.clone()),
                        category: cat.into(),
                        description: format!("{cat} batch #{seq}"),
                        amount_paise: amt,
                        payment_method: method.into(),
                        is_paid,
                        vendor_name: Some("Industrial Utility".into()),
                        receipt_attachment_id: att_opt,
                        notes: Some("10yr opex".into()),
                        idempotency_key: Some(format!("yr{year}_exp_{seq}")),
                    },
                )
                .unwrap();
                cstate.oracle.post(opex_account_for_category(cat), amt, 0);
                cstate.oracle.net_opex += amt;
                if is_paid {
                    cstate.oracle.post(OracleTotals::cash_acc(method), 0, amt);
                } else {
                    cstate.oracle.post(ACC_EXPENSES_PAYABLE, 0, amt);
                    if unpaid_expenses.len() < 1500 {
                        unpaid_expenses.push((rec.id, amt, method.into(), d_str));
                    }
                }
                year_created += 1;
            }
            sql_tx.commit().unwrap();
            i_exp = chunk_end;
        }
        // Settle sample unpaid expenses
        for (eid, amt, method, pdate) in unpaid_expenses.into_iter().take(400) {
            expenses::mark_expense_paid(&mut conn, &eid, Some(&method), Some(&pdate)).unwrap();
            cstate.oracle.post(ACC_EXPENSES_PAYABLE, amt, 0);
            cstate.oracle.post(OracleTotals::cash_acc(&method), 0, amt);
        }

        // 3. Linked Invoices (GST and Non-GST)
        let mut invoice_candidates = h1_inv_candidates;
        invoice_candidates.extend(h2_inv_candidates);
        for (tx_id, _, is_gst) in invoice_candidates.into_iter().take(inv_ops as usize) {
            let seq = cstate.op_seq;
            cstate.op_seq += 1;
            let (res, _inv) = exports::generate_linked_invoice_pdf(
                &mut conn,
                GenerateLinkedInvoiceInput {
                    invoice_number: Some(format!("INV{year:02}-{seq:06}")),
                    sale_transaction_id: tx_id,
                    is_gst_invoice: is_gst,
                    cgst_bps: if is_gst { 900 } else { 0 },
                    sgst_bps: if is_gst { 900 } else { 0 },
                    igst_bps: 0,
                    notes: Some("10yr invoice".into()),
                    terms: Some("Standard warranty".into()),
                },
            )
            .unwrap();
            assert!(res.data_b64.len() > 200);
            year_created += 1;
        }

        // 4. Payroll (daily attendance, advances, monthly payments)
        let mut adv_done = 0u64;
        for d in 0..payroll_days {
            let day_date = h1_start.checked_add_days(Days::new(d as u64)).unwrap().format("%Y-%m-%d").to_string();
            let items: Vec<AttendanceItemInput> = cstate
                .workers
                .iter()
                .enumerate()
                .map(|(idx, w)| {
                    let status = if (d + idx as i64) % 14 == 0 {
                        "half_day"
                    } else if (d + idx as i64) % 29 == 0 {
                        "absent"
                    } else {
                        "present"
                    };
                    let ot = if status == "present" && (d + idx as i64) % 9 == 0 {
                        5_000
                    } else {
                        0
                    };
                    AttendanceItemInput {
                        labour_id: w.id.clone(),
                        status: status.into(),
                        overtime_paise: ot,
                    }
                })
                .collect();
            let befores: Vec<(i64, i64, i64, i64)> = cstate.workers.iter().map(|w| w.totals()).collect();
            let marked = labour::mark_attendance(
                &mut conn,
                MarkAttendanceInput {
                    date: day_date,
                    records: items.clone(),
                },
            )
            .unwrap();
            assert_eq!(marked, NUM_WORKERS);
            for (idx, it) in items.iter().enumerate() {
                let earned_delta = if cstate.workers[idx].wage_type == "MONTHLY" {
                    it.overtime_paise
                } else {
                    match it.status.as_str() {
                        "present" => cstate.workers[idx].salary_paise + it.overtime_paise,
                        "half_day" => (cstate.workers[idx].salary_paise + 1) / 2 + it.overtime_paise,
                        _ => it.overtime_paise,
                    }
                };
                cstate.workers[idx].earned += earned_delta;
                cstate.workers[idx].apply_gl_delta(befores[idx], None, &mut cstate.oracle);
            }
            year_created += NUM_WORKERS as u64;

            if adv_done < adv_ops && (d % 2 == 0) {
                let batch_adv = ((adv_ops - adv_done).min(8)) as usize;
                for a in 0..batch_adv {
                    let widx = (d as usize + a) % NUM_WORKERS;
                    let in_h1 = d < (payroll_days / 2);
                    let adv_date = h1_start
                        .checked_add_days(Days::new(if in_h1 { (d as u64) % 180 } else { 183 + (d as u64) % 180 }))
                        .unwrap()
                        .format("%Y-%m-%d")
                        .to_string();
                    let seq = cstate.op_seq;
                    cstate.op_seq += 1;
                    let method = methods[(seq as usize) % 3]; // cash/upi/bank
                    let amt = 20_000 + (a as i64) * 5_000;
                    let before = cstate.workers[widx].totals();
                    labour::add_labour_advance_entry(
                        &mut conn,
                        AddLabourAdvanceEntryInput {
                            labour_id: cstate.workers[widx].id.clone(),
                            amount_paise: amt,
                            entry_date: Some(adv_date),
                            payment_method: Some(method.into()),
                            notes: Some("10yr worker advance".into()),
                            idempotency_key: Some(format!("yr{year}_adv_{seq}")),
                        },
                    )
                    .unwrap();
                    cstate.workers[widx].advances_given += amt;
                    cstate.workers[widx].apply_gl_delta(before, Some(method), &mut cstate.oracle);
                    adv_done += 1;
                    year_created += 1;
                }
            }
        }
        // Monthly salary payments across 12 months
        for m in 0..12i64 {
            let pay_dt = if m < 9 {
                format!("{fy_start_year}-{:02}-28", m + 4)
            } else {
                format!("{}-{:02}-28", fy_start_year + 1, m - 8)
            };
            let month_key = pay_dt[..7].to_string();
            for (widx, w) in cstate.workers.iter_mut().enumerate() {
                let seq = cstate.op_seq;
                cstate.op_seq += 1;
                let method = methods[(widx + m as usize) % 3];
                let pay_amt = if w.wage_type == "MONTHLY" { w.salary_paise } else { 900_000 };
                let before = w.totals();
                labour::pay_labour(
                    &mut conn,
                    PayLabourInput {
                        labour_id: w.id.clone(),
                        month: Some(month_key.clone()),
                        amount_paise: pay_amt,
                        overtime_paise: 0,
                        bonus_paise: 0,
                        deduction_paise: 0,
                        advance_deducted_paise: 0,
                        payment_method: Some(method.into()),
                        payment_date: Some(pay_dt.clone()),
                        notes: Some("10yr monthly payroll".into()),
                        idempotency_key: Some(format!("yr{year}_lpay_{seq}")),
                    },
                )
                .unwrap();
                if w.wage_type == "MONTHLY" {
                    w.earned += w.salary_paise;
                }
                w.cash_paid += pay_amt;
                w.apply_gl_delta(before, Some(method), &mut cstate.oracle);
                year_created += 1;
            }
        }

        let sim_seconds = sim_t0.elapsed().as_secs_f64();
        cstate.cumulative_created_ops += year_created;

        // Pre-cleanup 0-paise check
        cstate.oracle.check_all(&conn, &format!("year_{year}_pre_cleanup"));

        // 5. H1 Cleanup (~50% annual deletion) + special cleanup modes on Years 3 and 7
        let clean_t0 = Instant::now();
        let mut deleted_in_year = 0u64;
        // Use DELETE_RECORDS_BEFORE_DATE in Years 1 and 3, and CLOSE_FINANCIAL_PERIOD (FYy-H1) in even years & Years 5..10
        // so prior years' H2 records accumulate realistically to >1.2M remaining records out of 3.0M cumulative.
        let cleanup_op = if year % 2 == 1 && year <= 3 {
            "DELETE_RECORDS_BEFORE_DATE"
        } else {
            "CLOSE_FINANCIAL_PERIOD"
        };
        let req = if cleanup_op == "DELETE_RECORDS_BEFORE_DATE" {
            CleanupPreviewRequest {
                operation: cleanup_op.into(),
                customer_id: None,
                cutoff_date: Some(h1_cutoff.clone()),
                period_key: None,
                period_label: None,
                start_date: None,
                end_date: None,
                notes: Some(format!("{fy_label} H1 cleanup")),
            }
        } else {
            CleanupPreviewRequest {
                operation: cleanup_op.into(),
                customer_id: None,
                cutoff_date: None,
                period_key: Some(format!("FY{year}-H1")),
                period_label: Some(format!("{fy_label} H1 ({h1_start_str}..{h1_end_str})")),
                start_date: Some(h1_start_str.clone()),
                end_date: Some(h1_end_str.clone()),
                notes: Some(format!("{fy_label} H1 period close")),
            }
        };
        let preview = preview_cleanup(&conn, req).unwrap();
        assert!(preview.can_execute, "Year {year} cleanup blockers: {:?}", preview.blockers);
        let exec = execute_cleanup(
            &mut conn,
            &paths,
            &account_id,
            CleanupExecuteRequest {
                preview_id: preview.preview_id,
                pin: pin.into(),
                confirmation_phrase: CONFIRMATION_PHRASE.into(),
                acknowledge_backup_copies: true,
            },
        )
        .unwrap();
        assert!(exec.integrity_verified && exec.trial_balance_ok && exec.balance_mismatches == 0);
        deleted_in_year += (exec.deleted_transactions + exec.deleted_expenses) as u64;

        // Verify legal hold protection: both legal-hold parties still retain >0 H1 or overall transactions untouched by deletion
        for lhid in &cstate.legal_hold_party_ids {
            let status = get_customer_data_status(&conn, lhid).unwrap();
            assert!(status.legal_hold && !status.can_permanent_delete);
        }
        let lh_wstatus = get_worker_data_status(&conn, &cstate.workers[0].id).unwrap();
        assert!(lh_wstatus.legal_hold && !lh_wstatus.can_permanent_delete);

        // Years 3 and 7: exercise PERMANENT_DELETE_CUSTOMER, RESET_CUSTOMER_WITH_BALANCE, RESET_WORKER_LEDGER, DELETE_WORKER_BEFORE_DATE
        if year == 3 || year == 7 {
            let disp_cust_zero = customers::create_customer(
                &mut conn,
                CreateCustomerInput {
                    name: format!("Disposable Zero Cust Y{year}"),
                    phone: None,
                    business_name: None,
                    gst_number: None,
                    address: None,
                    notes: None,
                    opening_balance_paise: None,
                    opening_date: None,
                },
            )
            .unwrap();
            cstate.oracle.party_dues.insert(disp_cust_zero.id.clone(), 0);
            engine::post_sale(
                &mut conn,
                PostSaleInput {
                    customer_id: disp_cust_zero.id.clone(),
                    sale_type: "sent".into(),
                    items: vec![SaleItemInput {
                        product_id: None,
                        name: "Test Fan".into(),
                        unit: "Pcs".into(),
                        qty_milli: 1000,
                        price_paise: 100_000,
                        discount_paise: 0,
                        tax_bps: 0,
                        hsn_code: "8414".into(),
                        direct_cost_paise: Some(80_000),
                    }],
                    transportation_cost_paise: 0,
                    bill_discount_paise: 0,
                    cgst_paise: 0,
                    sgst_paise: 0,
                    igst_paise: 0,
                    paid_amount_paise: 100_000,
                    payment_method: Some("cash".into()),
                    reference_no: String::new(),
                    date: Some(format!("{fy_start_year}-11-05")),
                    receipt_attachment_id: None,
                    idempotency_key: format!("disp_zero_y{year}"),
                    notes: "disposable".into(),
                },
            )
            .unwrap();
            cstate.oracle.post(ACC_CASH, 100_000, 0);
            cstate.oracle.post(ACC_SALES, 0, 100_000);
            cstate.oracle.net_sales_rev += 100_000;
            cstate.oracle.net_direct_cost += 80_000;

            let p_del = preview_cleanup(
                &conn,
                CleanupPreviewRequest {
                    operation: "PERMANENT_DELETE_CUSTOMER".into(),
                    customer_id: Some(disp_cust_zero.id.clone()),
                    cutoff_date: None,
                    period_key: None,
                    period_label: None,
                    start_date: None,
                    end_date: None,
                    notes: None,
                },
            )
            .unwrap();
            assert!(p_del.can_execute, "zero cust blockers: {:?}", p_del.blockers);
            execute_cleanup(
                &mut conn,
                &paths,
                &account_id,
                CleanupExecuteRequest {
                    preview_id: p_del.preview_id,
                    pin: pin.into(),
                    confirmation_phrase: CONFIRMATION_PHRASE.into(),
                    acknowledge_backup_copies: true,
                },
            )
            .unwrap();
            cstate.oracle.party_dues.remove(&disp_cust_zero.id);
            deleted_in_year += 1;

            // RESET_CUSTOMER_WITH_BALANCE preserving carry-forward opening due
            let reset_cust = customers::create_customer(
                &mut conn,
                CreateCustomerInput {
                    name: format!("Reset CarryFwd Cust Y{year}"),
                    phone: None,
                    business_name: None,
                    gst_number: None,
                    address: None,
                    notes: None,
                    opening_balance_paise: None,
                    opening_date: None,
                },
            )
            .unwrap();
            cstate.oracle.party_dues.insert(reset_cust.id.clone(), 0);
            engine::post_sale(
                &mut conn,
                PostSaleInput {
                    customer_id: reset_cust.id.clone(),
                    sale_type: "sent".into(),
                    items: vec![SaleItemInput {
                        product_id: None,
                        name: "Test Fan".into(),
                        unit: "Pcs".into(),
                        qty_milli: 1000,
                        price_paise: 120_000,
                        discount_paise: 0,
                        tax_bps: 0,
                        hsn_code: "8414".into(),
                        direct_cost_paise: Some(90_000),
                    }],
                    transportation_cost_paise: 0,
                    bill_discount_paise: 0,
                    cgst_paise: 0,
                    sgst_paise: 0,
                    igst_paise: 0,
                    paid_amount_paise: 20_000,
                    payment_method: Some("cash".into()),
                    reference_no: String::new(),
                    date: Some(format!("{fy_start_year}-11-10")),
                    receipt_attachment_id: None,
                    idempotency_key: format!("disp_cf_y{year}"),
                    notes: "carry forward".into(),
                },
            )
            .unwrap();
            cstate.oracle.post(ACC_CASH, 20_000, 0);
            cstate.oracle.post(ACC_AR, 100_000, 0);
            cstate.oracle.post(ACC_SALES, 0, 120_000);
            cstate.oracle.net_sales_rev += 120_000;
            cstate.oracle.net_direct_cost += 90_000;
            *cstate.oracle.party_dues.get_mut(&reset_cust.id).unwrap() += 100_000;

            let p_rst = preview_cleanup(
                &conn,
                CleanupPreviewRequest {
                    operation: "RESET_CUSTOMER_WITH_BALANCE".into(),
                    customer_id: Some(reset_cust.id.clone()),
                    cutoff_date: None,
                    period_key: None,
                    period_label: None,
                    start_date: None,
                    end_date: None,
                    notes: None,
                },
            )
            .unwrap();
            assert!(p_rst.can_execute);
            let er = execute_cleanup(
                &mut conn,
                &paths,
                &account_id,
                CleanupExecuteRequest {
                    preview_id: p_rst.preview_id,
                    pin: pin.into(),
                    confirmation_phrase: CARRY_FORWARD_CONFIRMATION_PHRASE.into(),
                    acknowledge_backup_copies: true,
                },
            )
            .unwrap();
            assert_eq!(er.before_balance_paise, 100_000);
            assert_eq!(er.after_balance_paise, 100_000);

            // Worker cutoff delete & reset ledger on worker #2
            let w2_id = cstate.workers[2].id.clone();
            let p_wc = preview_cleanup(
                &conn,
                CleanupPreviewRequest {
                    operation: "DELETE_WORKER_BEFORE_DATE".into(),
                    customer_id: Some(w2_id.clone()),
                    cutoff_date: Some(h1_cutoff.clone()),
                    period_key: None,
                    period_label: None,
                    start_date: None,
                    end_date: None,
                    notes: None,
                },
            )
            .unwrap();
            if p_wc.can_execute {
                execute_cleanup(
                    &mut conn,
                    &paths,
                    &account_id,
                    CleanupExecuteRequest {
                        preview_id: p_wc.preview_id,
                        pin: pin.into(),
                        confirmation_phrase: CONFIRMATION_PHRASE.into(),
                        acknowledge_backup_copies: true,
                    },
                )
                .unwrap();
            }
            let p_wr = preview_cleanup(
                &conn,
                CleanupPreviewRequest {
                    operation: "RESET_WORKER_LEDGER".into(),
                    customer_id: Some(w2_id),
                    cutoff_date: None,
                    period_key: None,
                    period_label: None,
                    start_date: None,
                    end_date: None,
                    notes: None,
                },
            )
            .unwrap();
            if p_wr.can_execute {
                execute_cleanup(
                    &mut conn,
                    &paths,
                    &account_id,
                    CleanupExecuteRequest {
                        preview_id: p_wr.preview_id,
                        pin: pin.into(),
                        confirmation_phrase: CONFIRMATION_PHRASE.into(),
                        acknowledge_backup_copies: true,
                    },
                )
                .unwrap();
                let w2 = &mut cstate.workers[2];
                w2.opening = w2.opening + w2.earned - (w2.cash_paid + w2.advances_given);
                w2.earned = 0;
                w2.cash_paid = 0;
                w2.advances_given = 0;
            }
        }

        // Housekeeping + optional VACUUM on even years
        let hk = housekeeping::run_automatic_housekeeping(&conn, &paths).unwrap();
        let _ = hk;
        let mut vacuum_ran = false;
        let mut vacuum_reclaimed = 0u64;
        if year % 2 == 0 {
            let db_before_vac = file_bytes(&paths.db_path);
            let app_tmp = AppState::initialize(workspace.clone()).unwrap();
            let opt = housekeeping::optimize_database(&app_tmp).unwrap();
            drop(app_tmp);
            vacuum_ran = true;
            vacuum_reclaimed = opt.reclaimed_bytes.max(db_before_vac.saturating_sub(file_bytes(&paths.db_path)));
        }
        let cleanup_seconds = clean_t0.elapsed().as_secs_f64();
        cstate.cumulative_deleted_ops += deleted_in_year;

        // Post-cleanup 0-paise oracle + CAS integrity check
        cstate.oracle.check_all(&conn, &format!("year_{year}_post_cleanup"));
        assert!(
            storage::reconcile_attachments(&conn, &paths).unwrap().is_empty(),
            "Year {year}: reconcile_attachments reported missing or orphaned blobs!"
        );

        // 6. Local Backup, Retention & Encrypted Cloud Archive Sizing
        let bkp_t0 = Instant::now();
        let bkp = create_backup(&conn, &paths, None, &format!("yr{year:02}")).unwrap();
        let _ = apply_backup_retention(&paths).unwrap();
        let retained_entries = list_backups(&paths, None).unwrap();
        assert!(retained_entries.len() <= 3, "Local retention exceeded 3 backups: {}", retained_entries.len());

        let mut restore_verified = false;
        if year == 1 || year == 4 || year % 2 == 0 {
            let r_dir = tempfile::tempdir().unwrap();
            let r_paths = DbPaths::from_data_dir(r_dir.path().to_owned()).unwrap();
            let app_r = AppState::initialize(r_dir.path().to_owned()).unwrap();
            drop(app_r);
            validate_and_restore_backup(&r_paths, Path::new(&bkp.path)).unwrap();
            let r_conn = open_connection(&r_paths.db_path).unwrap();
            cstate.oracle.check_all(&r_conn, &format!("year_{year}_local_restore"));
            assert!(storage::reconcile_attachments(&r_conn, &r_paths).unwrap().is_empty());
            restore_verified = true;
        }

        let enc_path = checkpoints.join(format!("year_{year:02}.hisab.enc"));
        let dfp = hisab_desktop_lib::cloud::compute_dataset_fingerprint(&conn).unwrap();
        let biz_id = hisab_desktop_lib::db::get_db_instance_id(&conn).unwrap();
        let enc_sum = encrypt_backup_folder_to_file(
            Path::new(&bkp.path),
            &enc_path,
            &recovery_pass,
            &biz_id,
            "Hisab 10-Year Adaptive Fans Pvt Ltd",
            &bkp.backup_id,
            &bkp.created_at,
            &dfp,
        )
        .unwrap();
        let enc_bytes = file_bytes(&enc_path);
        let backup_encrypt_seconds = bkp_t0.elapsed().as_secs_f64();

        // Benchmarks on live database
        let t0 = Instant::now();
        let _dash = analytics::get_dashboard_stats(&conn, &DateRangeFilter::default()).unwrap();
        let bench_dashboard_ms = t0.elapsed().as_secs_f64() * 1000.0;

        let t0 = Instant::now();
        let _custs = customers::list_customers(&conn, &CustomerListFilter { page: Some(1), limit: Some(50), ..Default::default() }).unwrap();
        let bench_customers_ms = t0.elapsed().as_secs_f64() * 1000.0;

        let t0 = Instant::now();
        let _txs = ledger::list_transactions(&conn, &TransactionFilter { page: Some(1), limit: Some(50), ..Default::default() }).unwrap();
        let bench_transactions_ms = t0.elapsed().as_secs_f64() * 1000.0;

        let t0 = Instant::now();
        let _pnl = get_profit_and_loss(&conn, None, None).unwrap();
        let bench_pnl_ms = t0.elapsed().as_secs_f64() * 1000.0;

        let t0 = Instant::now();
        let _tb = get_trial_balance(&conn, None).unwrap();
        let bench_tb_ms = t0.elapsed().as_secs_f64() * 1000.0;

        let exp_filter = TransactionFilter {
            customer_id: Some(cstate.party_ids[5].clone()),
            page: Some(1),
            limit: Some(500),
            ..Default::default()
        };
        let t0 = Instant::now();
        let xres = exports::export_transactions_xlsx(&conn, &exp_filter).unwrap();
        assert!(!xres.data_b64.is_empty());
        let bench_xlsx_ms = t0.elapsed().as_secs_f64() * 1000.0;

        let t0 = Instant::now();
        let pres = exports::export_transactions_pdf(&conn, &exp_filter).unwrap();
        assert!(!pres.data_b64.is_empty());
        let bench_pdf_ms = t0.elapsed().as_secs_f64() * 1000.0;

        let objects_dir = paths.attachments_dir.join("objects");
        let thumbs_dir = paths.attachments_dir.join("thumbs");
        let rep = YearReport {
            year_index: year,
            fy_label: fy_label.clone(),
            scale_pct: scale,
            new_ops_created: year_created,
            cumulative_created_ops: cstate.cumulative_created_ops,
            cleanup_operation: cleanup_op.into(),
            deleted_ops_in_year: deleted_in_year,
            cumulative_deleted_ops: cstate.cumulative_deleted_ops,
            remaining_db_ops: db_operational_counts(&conn),
            unique_attachment_blobs: count_files_recursive(&objects_dir),
            db_bytes: file_bytes(&paths.db_path),
            wal_bytes: file_bytes(&paths.db_path.with_extension("db-wal")),
            objects_bytes: dir_bytes(&objects_dir),
            thumbs_bytes: dir_bytes(&thumbs_dir),
            local_backup_bytes: dir_bytes(Path::new(&bkp.path)),
            compressed_tar_gz_bytes: enc_sum.header.plaintext_size_bytes,
            encrypted_archive_bytes: enc_bytes,
            archive_path: enc_path.to_string_lossy().into_owned(),
            archive_sha256: enc_sum.ciphertext_sha256.clone(),
            vacuum_ran,
            vacuum_reclaimed_bytes: vacuum_reclaimed,
            restore_verified,
            rss_kb: current_rss_kb(),
            sim_seconds,
            cleanup_seconds,
            backup_encrypt_seconds,
            bench_dashboard_ms,
            bench_customers_ms,
            bench_transactions_ms,
            bench_pnl_ms,
            bench_tb_ms,
            bench_xlsx_ms,
            bench_pdf_ms,
        };

        // Adaptive ceiling feedback for next year (keep <= ARCHIVE_TARGET_BYTES = 900 MiB)
        let mib = enc_bytes as f64 / (1024.0 * 1024.0);
        if enc_bytes > ARCHIVE_TARGET_BYTES * 90 / 100 {
            cstate.current_scale_pct = 35;
        } else if enc_bytes > ARCHIVE_TARGET_BYTES * 80 / 100 && cstate.current_scale_pct > 55 {
            cstate.current_scale_pct = 55;
        } else if enc_bytes > ARCHIVE_TARGET_BYTES * 70 / 100 && cstate.current_scale_pct > 75 {
            cstate.current_scale_pct = 75;
        }

        assert!(
            enc_sum.header.plaintext_size_bytes <= 1024 * 1024 * 1024,
            "Compressed archive exceeded 1 GiB ceiling at Year {year}: {} bytes",
            enc_sum.header.plaintext_size_bytes
        );

        println!(
            "YEAR_{year:02}_OK fy={fy_label} new={year_created} cum={} del_yr={deleted_in_year} rem={} blobs={} db_mb={:.1} enc_mb={mib:.2} next_scale={}% sim={sim_seconds:.1}s",
            cstate.cumulative_created_ops,
            rep.remaining_db_ops,
            rep.unique_attachment_blobs,
            rep.db_bytes as f64 / (1024.0 * 1024.0),
            cstate.current_scale_pct,
        );

        serde_json::to_writer_pretty(
            File::create(checkpoints.join(format!("year_{year:02}_report.json"))).unwrap(),
            &rep,
        )
        .unwrap();
        cstate.year_reports.push(rep);
        cstate.completed_years = year;
        serde_json::to_writer_pretty(File::create(&checkpoint_path).unwrap(), &cstate).unwrap();
    }

    // Statutory GST 72-month retention check on an isolated cloned copy (proves 2025-11-15 GST invoice is never deleted)
    if max_year >= 4 {
        let clone_dir = tempfile::tempdir().unwrap();
        let cpaths = DbPaths::from_data_dir(clone_dir.path().to_owned()).unwrap();
        let app_c = AppState::initialize(clone_dir.path().to_owned()).unwrap();
        drop(app_c);
        fs::copy(&paths.db_path, &cpaths.db_path).unwrap();
        let mut cconn = open_connection(&cpaths.db_path).unwrap();
        let gst_cust = customers::create_customer(
            &mut cconn,
            CreateCustomerInput {
                name: "GST Protected Statutory Party".into(),
                phone: None,
                business_name: None,
                gst_number: Some("36AABCT9999A1Z1".into()),
                address: None,
                notes: None,
                opening_balance_paise: None,
                opening_date: None,
            },
        )
        .unwrap();
        let sres = engine::post_sale(
            &mut cconn,
            PostSaleInput {
                customer_id: gst_cust.id,
                sale_type: "sent".into(),
                items: vec![SaleItemInput {
                    product_id: None,
                    name: "BLDC Ceiling Fan".into(),
                    unit: "Pcs".into(),
                    qty_milli: 2000,
                    price_paise: 200_000,
                    discount_paise: 0,
                    tax_bps: 1800,
                    hsn_code: "841451".into(),
                    direct_cost_paise: Some(140_000),
                }],
                transportation_cost_paise: 0,
                bill_discount_paise: 0,
                cgst_paise: 36_000,
                sgst_paise: 36_000,
                igst_paise: 0,
                paid_amount_paise: 472_000,
                payment_method: Some("upi".into()),
                reference_no: "GST-2025".into(),
                date: Some("2025-11-15".into()),
                receipt_attachment_id: None,
                idempotency_key: "gst_statutory_2025_11_15".into(),
                notes: "GST statutory retention test".into(),
            },
        )
        .unwrap();
        exports::generate_linked_invoice_pdf(
            &mut cconn,
            GenerateLinkedInvoiceInput {
                invoice_number: Some("GST-2025-STAT01".into()),
                sale_transaction_id: sres.tx_id.clone(),
                is_gst_invoice: true,
                cgst_bps: 900,
                sgst_bps: 900,
                igst_bps: 0,
                notes: None,
                terms: None,
            },
        )
        .unwrap();
        let p_gst = preview_cleanup(
            &cconn,
            CleanupPreviewRequest {
                operation: "DELETE_RECORDS_BEFORE_DATE".into(),
                customer_id: None,
                cutoff_date: Some("2026-01-01".into()),
                period_key: None,
                period_label: None,
                start_date: None,
                end_date: None,
                notes: None,
            },
        )
        .unwrap();
        assert!(
            p_gst.protected_tx_skipped >= 1,
            "2025-11-15 GST invoice must be protected from deletion! skipped={}",
            p_gst.protected_tx_skipped
        );
        if p_gst.can_execute {
            let clone_acc: String = cconn
                .query_row("SELECT id FROM auth_account WHERE username = 'business'", [], |r| r.get(0))
                .unwrap();
            execute_cleanup(
                &mut cconn,
                &cpaths,
                &clone_acc,
                CleanupExecuteRequest {
                    preview_id: p_gst.preview_id,
                    pin: pin.into(),
                    confirmation_phrase: CONFIRMATION_PHRASE.into(),
                    acknowledge_backup_copies: true,
                },
            )
            .unwrap();
            let exists_after: i64 = cconn
                .query_row(
                    "SELECT COUNT(*) FROM transactions WHERE id = ?1",
                    [&sres.tx_id],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(exists_after, 1, "Protected 2025-11-15 GST sale was deleted!");
        }
        println!("GST_STATUTORY_RETENTION_2025_11_15_VERIFIED protected_skipped={}", p_gst.protected_tx_skipped);
    }

    println!(
        "CAMPAIGN_COMPLETE completed_years={} cumulative_created={} cumulative_deleted={} remaining_ops={}",
        cstate.completed_years,
        cstate.cumulative_created_ops,
        cstate.cumulative_deleted_ops,
        db_operational_counts(&conn)
    );
}

#[test]
#[ignore = "package existing unpacked Year-10 backup folder with its real SQLite db_instance_id for Windows GUI cloud recovery"]
fn campaign_04_package_yr10_ui_archive() {
    let ws = PathBuf::from(
        std::env::var("HISAB_10YR_WORKSPACE").unwrap_or_else(|_| {
            "/Users/manthanjaiswal/.gemini/antigravity/brain/212d5584-fffa-4967-b045-b8dd256223e6/scratch/hisab_10yr_workspace".into()
        }),
    );
    let ckpt = PathBuf::from(
        std::env::var("HISAB_10YR_CHECKPOINTS").unwrap_or_else(|_| {
            "/Users/manthanjaiswal/.gemini/antigravity/brain/212d5584-fffa-4967-b045-b8dd256223e6/scratch/hisab_10yr_checkpoints".into()
        }),
    );
    let pass = std::env::var("HISAB_RECOVERY_PASS").unwrap_or_else(|_| "Hisab10Yr!QA2026#".into());
    let bkp_dir = ws.join("backups").join("hisab_backup_20261207T083255Z_yr10");
    assert!(bkp_dir.is_dir(), "Missing unpacked yr10 backup at {}", bkp_dir.display());
    let conn = open_connection(&ws.join("data").join("hisab.db")).unwrap();
    let biz_id = hisab_desktop_lib::db::get_db_instance_id(&conn).unwrap();
    let dfp = hisab_desktop_lib::cloud::compute_dataset_fingerprint(&conn).unwrap();
    let out_enc = ckpt.join("year_10_ui.hisab.enc");
    let sum = encrypt_backup_folder_to_file(
        &bkp_dir,
        &out_enc,
        &pass,
        &biz_id,
        "Hisab 10-Year Adaptive Fans Pvt Ltd",
        "hisab_backup_20261207T083255Z_yr10_ui",
        "2026-12-07T08:33:00Z",
        &dfp,
    )
    .unwrap();
    println!(
        "YR10_UI_ARCHIVE_READY biz_id={} bytes={} sha256={}",
        biz_id,
        fs::metadata(&out_enc).unwrap().len(),
        sum.ciphertext_sha256
    );
}


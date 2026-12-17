use crabclip::db::{AppInfo, Db, Filter, Inserted, Rep, SEALED_PREVIEW};
use crabclip::ingest::{Capture, build};
use crabclip::settings::Settings;

fn capture(ts: i64, text: &str) -> Capture {
    Capture {
        ts,
        reps: vec![
            Rep { item: 0, uti: "public.utf8-plain-text".into(), data: text.as_bytes().to_vec() },
            Rep { item: 0, uti: "public.rtf".into(), data: format!("{{\\rtf1 {text}}}").into_bytes() },
        ],
        app: AppInfo { bundle: Some("com.test.app".into()), name: Some("App".into()), path: None },
        ..Default::default()
    }
}

fn search(db: &Db, q: &str) -> Vec<i64> {
    db.search(&Filter { query: q, starred: false, app: None }, 100).unwrap()
}

fn insert(db: &Db, ts: i64, text: &str) -> Inserted {
    db.insert(&build(capture(ts, text), &Settings::default()).unwrap(), 3).unwrap()
}

#[test]
fn urls_are_tagged_and_tags_filter() {
    let db = Db::open_memory().unwrap();
    let u = insert(&db, 1, "https://example.com/pricing").id();
    let t = insert(&db, 2, "just some words").id();
    assert_eq!(db.tags(u).unwrap(), vec!["url"]);
    assert!(db.tags(t).unwrap().is_empty());
    assert_eq!(search(&db, "tag:url"), vec![u]);

    let got = db.set_tags(t, &["  #Work Stuff ".into(), "work-stuff".into(), "".into()]).unwrap();
    assert_eq!(got, vec!["work-stuff"]);
    assert_eq!(search(&db, "tag:work-stuff"), vec![t]);
    assert_eq!(search(&db, "work-stuff"), vec![t], "tags are searchable words too");
    assert!(search(&db, "tag:url tag:work-stuff").is_empty());
    assert_eq!(db.all_tags().unwrap(), vec![("url".to_string(), 1), ("work-stuff".to_string(), 1)]);
}

#[test]
fn password_tag_seals_and_unseals() {
    crabclip::vault::use_key([7u8; 32]);
    let db = Db::open_memory().unwrap();
    let secret = "hunter2-correct-horse-battery";
    let id = insert(&db, 1, secret).id();
    let before = db.reps(id).unwrap();

    db.set_tags(id, &["password".into()]).unwrap();
    // Stored encrypted, shown hidden, not searchable by content.
    let (preview, text_z, hash): (String, Vec<u8>, Vec<u8>) = db
        .conn
        .query_row("SELECT preview, text_z, hash FROM clips WHERE id=?", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap();
    assert_eq!(preview, SEALED_PREVIEW);
    assert!(crabclip::vault::is_sealed(&text_z));
    assert!(hash.starts_with(b"pw:"));
    let raw: Vec<Vec<u8>> = {
        let mut st = db.conn.prepare("SELECT data FROM reps WHERE clip_id=?").unwrap();
        st.query_map([id], |r| r.get(0)).unwrap().map(|r| r.unwrap()).collect()
    };
    assert!(raw.iter().all(|d| !d.windows(7).any(|w| w == b"hunter2")), "plain bytes left in reps");
    assert!(search(&db, "hunter2").is_empty());
    assert_eq!(search(&db, "tag:password"), vec![id]);
    // Recall still gives back exactly what was copied.
    assert_eq!(db.reps(id).unwrap(), before);
    assert_eq!(db.detail(id).unwrap().unwrap().text.as_deref(), Some(secret));

    // Copying it again bumps the sealed clip instead of storing it in clear.
    assert_eq!(insert(&db, 5, secret), Inserted::Existing(id));
    assert_eq!(db.count().unwrap(), 1);
    assert!(search(&db, "hunter2").is_empty());

    // Removing the tag restores it.
    db.set_tags(id, &[]).unwrap();
    assert_eq!(db.row(id).unwrap().unwrap().preview, secret);
    assert_eq!(search(&db, "hunter2"), vec![id]);
    assert_eq!(db.reps(id).unwrap(), before);
    assert_eq!(insert(&db, 9, secret), Inserted::Existing(id));
}

#[test]
fn ocr_never_lands_on_a_sealed_clip() {
    crabclip::vault::use_key([7u8; 32]);
    let db = Db::open_memory().unwrap();
    let id = insert(&db, 1, "recovery codes 1234-5678-9999").id();
    db.set_tags(id, &["password".into()]).unwrap();
    // The OCR worker finished reading the image before the seal.
    db.set_ocr(id, Some("RECOVERY-CODE 1234-5678"), 1).unwrap();
    let ocr: Option<String> = db.conn.query_row("SELECT ocr_text FROM clips WHERE id=?", [id], |r| r.get(0)).unwrap();
    assert_eq!(ocr, None);
    assert!(db.get_setting("vault_check").is_some(), "key fingerprint stored on first seal");
}

#[test]
fn sealing_leaves_no_plaintext_in_the_files() {
    crabclip::vault::use_key([7u8; 32]);
    let dir = std::env::temp_dir().join(format!("crabclip-seal-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("t.db");
    let secret = "zebra-unicorn-sapphire-4417";
    {
        let db = Db::open(&path).unwrap();
        for i in 0..50 {
            insert(&db, i, &format!("filler clip number {i} with some words"));
        }
        let id = insert(&db, 100, secret).id();
        db.set_tags(id, &["password".into()]).unwrap();
        db.scrub().unwrap();
        assert!(search(&db, "sapphire").is_empty());
        // While the app keeps the database open (no closing checkpoint).
        for suffix in ["", "-wal", "-shm"] {
            let f = std::path::PathBuf::from(format!("{}{suffix}", path.display()));
            let bytes = std::fs::read(&f).unwrap_or_default();
            assert!(!bytes.windows(secret.len()).any(|w| w == secret.as_bytes()), "secret found in {}", f.display());
            assert!(!bytes.windows(8).any(|w| w == b"sapphire"), "fragment found in {}", f.display());
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pasted_clips_move_stay_or_get_a_copy() {
    let db = Db::open_memory().unwrap();
    let a = insert(&db, 1, "first clip text").id();
    let b = insert(&db, 2, "second clip text").id();
    db.set_tags(b, &["work".into()]).unwrap();
    db.set_star(b, true).unwrap();
    assert_eq!(search(&db, ""), vec![b, a]);

    // "keep": only counted.
    db.touch_pasted(a, 3, false).unwrap();
    assert_eq!(search(&db, ""), vec![b, a]);
    // "move" (the default).
    db.touch_pasted(a, 4, true).unwrap();
    assert_eq!(search(&db, ""), vec![a, b]);

    // "copy": a new clip on the top, the original where it was.
    let c = db.copy_to_top(b, 5).unwrap();
    assert_eq!(search(&db, ""), vec![c, a, b]);
    assert_eq!(db.reps(c).unwrap(), db.reps(b).unwrap());
    let d = db.detail(c).unwrap().unwrap();
    assert_eq!(d.text.as_deref(), Some("second clip text"));
    assert_eq!(d.tags, vec!["work"]);
    assert!(!d.starred, "the star stays on the original");
    assert_eq!(search(&db, "second"), vec![c, b]);
    assert_eq!(search(&db, "tag:work"), vec![c, b]);
    // A copy of a copy, and copying the text again still finds the original.
    let e = db.copy_to_top(c, 6).unwrap();
    assert_eq!(search(&db, "second"), vec![e, c, b]);
    assert_eq!(insert(&db, 7, "second clip text"), Inserted::Existing(b));
    assert_eq!(search(&db, ""), vec![b, e, c, a]);
    // Deleting the original leaves the copies.
    db.delete(b).unwrap();
    assert_eq!(search(&db, "second"), vec![e, c]);
}

#[test]
fn sealing_a_clip_seals_its_copies() {
    crabclip::vault::use_key([7u8; 32]);
    let db = Db::open_memory().unwrap();
    let secret = "hunter2-copied-twice-battery";
    let id = insert(&db, 1, secret).id();
    let copy = db.copy_to_top(id, 2).unwrap();
    assert_eq!(search(&db, "hunter2"), vec![copy, id]);

    db.set_tags(id, &["password".into()]).unwrap();
    assert!(search(&db, "hunter2").is_empty(), "no copy left in clear");
    assert_eq!(db.row(copy).unwrap().unwrap().preview, SEALED_PREVIEW);
    assert_eq!(db.tags(copy).unwrap(), vec!["password"]);
    assert_eq!(db.detail(copy).unwrap().unwrap().text.as_deref(), Some(secret));
    assert_eq!(insert(&db, 3, secret), Inserted::Existing(id));
    // With the original gone, a sealed copy still catches the secret.
    db.delete(id).unwrap();
    assert_eq!(insert(&db, 4, secret), Inserted::Existing(copy));
    assert_eq!(db.count().unwrap(), 1);

    // Unsealed again, the copy keeps a hash of its own.
    db.set_tags(copy, &[]).unwrap();
    assert_eq!(search(&db, "hunter2"), vec![copy]);
    let again = insert(&db, 5, secret).id();
    assert_ne!(again, copy);
}

#[test]
fn rebuilding_a_copy_keeps_it_apart() {
    let db = Db::open_memory().unwrap();
    let id = insert(&db, 1, "the same words").id();
    let copy = db.copy_to_top(id, 2).unwrap();
    // As the startup file-reference fix does: the same content rebuilt.
    let same = build(capture(3, "the same words"), &Settings::default()).unwrap();
    assert_eq!(db.set_text(copy, &same, 3).unwrap(), copy);
    assert_eq!(search(&db, "same"), vec![copy, id]);
    // New text makes it a clip of its own; the original's text merges into it.
    let other = build(capture(4, "other words"), &Settings::default()).unwrap();
    assert_eq!(db.set_text(copy, &other, 3).unwrap(), copy);
    assert_eq!(db.set_text(copy, &same, 3).unwrap(), id);
    assert_eq!(db.count().unwrap(), 1);
}

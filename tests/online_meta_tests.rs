use lumina_gpui::core::lyrics::parse_lrc;
use lumina_gpui::core::online_meta::{download_kugou_lrc, search_kugou, to_simplified_chinese};

#[test]
fn test_traditional_to_simplified_chinese() {
    let input = "[00:15.20]燒烤店的老闆說 '嗨，美女來坐坐'\n[00:20.00]回到十平的房間 一點逼仄擠著油脂味\n[00:25.00]緣起緣滅於唾液腸胃";
    let out = to_simplified_chinese(input);
    assert!(out.contains("[00:15.20]烧烤店的老板说 '嗨，美女来坐坐'"));
    assert!(out.contains("回到十平的房间 一点逼仄挤着油脂味"));
    assert!(out.contains("缘起缘灭于唾液肠胃"));
}

#[test]
fn test_live_kugou_no_login_search_and_lrc() {
    let cands = search_kugou("五块钱的伞", "ChiliChill", 218.0);
    assert!(!cands.is_empty(), "Expected KuGou candidates");
    let first = &cands[0];
    let lrc = download_kugou_lrc(
        first.kugou_id.as_deref().unwrap(),
        first.kugou_accesskey.as_deref().unwrap(),
    )
    .expect("Should download KuGou LRC without login");
    let parsed = parse_lrc(&lrc);
    assert!(parsed.synced && parsed.lines.len() > 5);
}

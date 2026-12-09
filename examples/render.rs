//! Native GDI render previews, outside the game. Does not write player progress.
fn main() {
    let out = std::path::PathBuf::from(std::env::args().nth(1).expect("output folder"));
    std::fs::create_dir_all(&out).unwrap();
    achievements::locale::set(achievements::locale::Locale::Pt);
    let p = achievements::state::Progress::from_text("1 100 5\n2 100 5\n13 18 0\n15 33 0\n49 100 6\n");
    let icons = achievements::icons::load_all(&out.join("icons"));
    std::fs::write(out.join("toast.bmp"), achievements::draw::toast(0, icons[0].as_ref(), 1.0).expect("GDI canvas unavailable").to_bmp()).unwrap();
    for page in 0..achievements::draw::pages() {
        std::fs::write(out.join(format!("list{}.bmp",page+1)), achievements::draw::list(&p, &icons, page, 1.0, 1080).expect("GDI canvas unavailable").to_bmp()).unwrap();
    }
}

//! Виджеты и пункты меню — из общего крейта `uare-ui`.

pub use uare_ui::controls::*;
pub use uare_ui::menu;
pub use uare_ui::widgets::*;

#[cfg(test)]
mod controls_tests {
    /// Элементы управления — только из `uare-ui` (поля, ползунки, тумблеры, сегменты), чтобы обе
    /// программы выглядели одинаково и их не приходилось выискивать по интерфейсу.
    #[test]
    fn no_raw_egui_controls() {
        fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, out);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    out.push(p);
                }
            }
        }
        let mut files = Vec::new();
        walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
        let mut bad = Vec::new();
        for f in files {
            let src = std::fs::read_to_string(&f).unwrap();
            for (line, text) in uare_ui::number::raw_egui_controls(&src) {
                bad.push(format!("{}:{line}: {text}", f.display()));
            }
        }
        assert!(bad.is_empty(), "raw egui controls, use uare-ui:\n{}", bad.join("\n"));
    }
}

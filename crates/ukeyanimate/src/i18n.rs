//! Язык интерфейса. Исходные строки в коде — русские; `tr()` подменяет их английскими
//! по словарю `en.rs`. Строка без перевода показывается как есть — так её легко заметить.

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Lang {
    Ru,
    En,
}

impl Lang {
    /// Язык системы: русский для ru_*, иначе английский.
    pub fn from_env() -> Self {
        let v = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()));
        match v {
            Some(v) if !v.to_lowercase().starts_with("ru") => Lang::En,
            _ => Lang::Ru,
        }
    }
}

static LANG: AtomicU8 = AtomicU8::new(0);

pub fn set(lang: Lang) {
    LANG.store(lang as u8, Ordering::Relaxed);
    // строки общего крейта (вкладки, «О программе») — на том же языке
    uare_ui::i18n::set_lang(match lang {
        Lang::Ru => uare_ui::i18n::Lang::Ru,
        Lang::En => uare_ui::i18n::Lang::En,
    });
}

pub fn lang() -> Lang {
    if LANG.load(Ordering::Relaxed) == Lang::En as u8 {
        Lang::En
    } else {
        Lang::Ru
    }
}

static EN: LazyLock<HashMap<&'static str, &'static str>> = LazyLock::new(|| crate::en::PAIRS.iter().copied().collect());

/// Перевод строки интерфейса.
pub fn tr(ru: &'static str) -> &'static str {
    match lang() {
        Lang::Ru => ru,
        Lang::En => EN.get(ru).copied().unwrap_or(ru),
    }
}

/// Перевод шаблона с подстановкой `{}` по порядку.
pub fn tf(ru: &'static str, args: &[&dyn Display]) -> String {
    let tpl = tr(ru);
    let mut out = String::with_capacity(tpl.len() + 16);
    let mut args = args.iter();
    let mut rest = tpl;
    while let Some(i) = rest.find("{}") {
        out.push_str(&rest[..i]);
        if let Some(a) = args.next() {
            out.push_str(&a.to_string());
        }
        rest = &rest[i + 2..];
    }
    out.push_str(rest);
    out
}

/// Перевод динамической строки (например, сообщений ядра): точное совпадение
/// или шаблон с одной подстановкой `{}`.
pub fn t_dyn(s: &str) -> String {
    if lang() == Lang::Ru {
        return s.to_owned();
    }
    if let Some(v) = EN.get(s) {
        return (*v).to_owned();
    }
    for (ru, en) in crate::en::PAIRS {
        if let Some((pre, post)) = ru.split_once("{}") {
            if !post.contains("{}") && s.len() >= pre.len() + post.len() && s.starts_with(pre) && s.ends_with(post) {
                return en.replacen("{}", &s[pre.len()..s.len() - post.len()], 1);
            }
        }
    }
    s.to_owned()
}

/// Цепочка ошибки с переводом каждого звена.
pub fn t_err(e: &anyhow::Error) -> String {
    e.chain().map(|c| t_dyn(&c.to_string())).collect::<Vec<_>>().join(": ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_and_dictionary() {
        set(Lang::En);
        assert_eq!(tf("Скопировано ключей: {}", &[&3]), "Keys copied: 3");
        assert_eq!(tr("нет такой строки"), "нет такой строки");
        set(Lang::Ru);
        assert_eq!(tf("Скопировано ключей: {}", &[&3]), "Скопировано ключей: 3");
    }

    /// Каждой строке из словаря — непустой перевод с тем же числом подстановок.
    #[test]
    fn dictionary_consistent() {
        let mut seen = std::collections::HashSet::new();
        for (ru, en) in crate::en::PAIRS {
            assert!(seen.insert(*ru), "повтор: {ru}");
            assert!(!en.is_empty(), "пусто: {ru}");
            assert_eq!(ru.matches("{}").count(), en.matches("{}").count(), "{ru}");
        }
    }

    /// Каждая `tr("…")`/`tf("…")` в коде есть в словаре, и нет русских строк мимо перевода.
    #[test]
    fn every_ui_string_translated() {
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
        let keys: std::collections::HashSet<&str> = crate::en::PAIRS.iter().map(|(ru, _)| *ru).collect();
        // строки, которые намеренно не переводятся
        let keep = ["Язык / Language", "Русский", "нет поля version"];
        let mut problems = Vec::new();
        // словарь и сам модуль перевода (его тесты) не проверяем
        for f in files.iter().filter(|f| !f.ends_with("en.rs") && !f.ends_with("i18n.rs")) {
            let src = std::fs::read_to_string(f).unwrap();
            for line in src.lines().map(str::trim_start).filter(|l| !l.starts_with("//")) {
                let mut rest = line;
                while let Some(start) = rest.find('"') {
                    let before = &rest[..start];
                    let Some(len) = rest[start + 1..].find('"') else { break };
                    let lit = &rest[start + 1..start + 1 + len];
                    rest = &rest[start + len + 2..];
                    if !lit.chars().any(|c| matches!(c, 'а'..='я' | 'А'..='Я' | 'ё' | 'Ё')) || keep.contains(&lit) {
                        continue;
                    }
                    // внутренние сообщения о невозможных ситуациях пользователь не видит
                    if before.ends_with("expect(") {
                        continue;
                    }
                    // двуязычные данные со своей парой `en:` (пресеты стартового экрана)
                    if before.ends_with("ru: ") {
                        continue;
                    }
                    let wrapped = before.ends_with("tr(") || before.ends_with("tf(");
                    if !wrapped {
                        problems.push(format!("{}: не через tr(): {lit}", f.display()));
                    } else if !keys.contains(lit) {
                        problems.push(format!("{}: нет в словаре: {lit}", f.display()));
                    }
                }
            }
        }
        assert!(problems.is_empty(), "{}", problems.join("\n"));
    }
}

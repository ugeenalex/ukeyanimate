//! Пример из docs/UKEY_FORMAT.md должен читаться и давать ожидаемую позу.

use ukey_core::Project;

fn example_json() -> String {
    let doc = include_str!("../../../docs/UKEY_FORMAT.md");
    let section = &doc[doc.find("## 11.").expect("раздел 11")..];
    let start = section.find("```json").expect("блок json") + "```json".len();
    let end = start + section[start..].find("```").expect("конец блока");
    section[start..end].to_owned()
}

#[test]
fn spec_example_loads_and_evaluates() {
    let dir = std::env::temp_dir().join("ukey_spec_example");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("example.ukey");
    std::fs::write(&path, example_json()).unwrap();

    let p = Project::load(&path).expect("пример из спецификации читается");
    assert_eq!(p.rig.parts.len(), 2);
    assert_eq!(p.rig.states[0].name, "idle");

    let state = &p.rig.states[0];
    let items = p.rig.evaluate(Some(state), 8.0);
    assert_eq!(items.len(), 2);
    // голова (z = 1) рисуется последней
    assert_eq!(p.rig.parts[items[1].part].name, "Голова");
    let head = items[1].part;
    let rot = p.rig.local(head, Some(state), 8.0).rot;
    assert!((rot - 0.08).abs() < 1e-6);
}

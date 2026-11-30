# Конвертер иконок Iconify в статичные SVG (SMIL-анимации, если есть, сводятся к финальному кадру).
# Использование: npm pack @iconify-json/tabler && tar xzf *.tgz && python3 iconify_to_static.py <out_dir> <icon>...
import json, re, sys, xml.etree.ElementTree as ET
d = json.load(open('package/icons.json'))
names = sys.argv[2:]
out = sys.argv[1]
for n in names:
    body = d['icons'][n]['body']
    root = ET.fromstring(f'<svg xmlns="http://www.w3.org/2000/svg">{body}</svg>')
    # Убираем SMIL-анимации: применяем финальное значение к родителю.
    for parent in root.iter():
        for ch in list(parent):
            tag = ch.tag.split('}')[-1]
            if tag in ('animate', 'set', 'animateTransform'):
                attr = ch.get('attributeName')
                final = ch.get('to') or (ch.get('values') or '').split(';')[-1].strip()
                if attr and final and tag != 'animateTransform':
                    parent.set(attr, final)
                parent.remove(ch)
    for el in root.iter():
        for k, v in list(el.attrib.items()):
            if v == 'currentColor':
                el.set(k, '#ffffff')
        if 'stroke-dasharray' in el.attrib and 'stroke-dashoffset' not in el.attrib:
            pass
    inner = ''.join(ET.tostring(c, encoding='unicode') for c in root)
    inner = re.sub(r'ns0:|xmlns:ns0="[^"]*"', '', inner)
    svg = f'<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24">{inner}</svg>\n'
    open(f'{out}/{n}.svg', 'w').write(svg)
print('ok', len(names))

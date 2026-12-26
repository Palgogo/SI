#!/usr/bin/env python3
"""Build a playable Russian SIQ from attributed NASA still photographs."""
import sys
import xml.etree.ElementTree as ET
from pathlib import Path
from zipfile import ZipFile, ZipInfo, ZIP_DEFLATED

ROOT = Path(__file__).parent
NS = "https://github.com/VladimirKhil/SI/blob/master/assets/siq_5.xsd"
ET.register_namespace("", NS)

def ele(parent, tag, attrib=None, text=None):
    item = ET.SubElement(parent, f"{{{NS}}}{tag}", attrib or {})
    item.text = text
    return item

def text(v): return ("text", v)
def photo(v): return ("image", v)

themes = [
    ("Космос в кадре", [
        ([photo("moon.jpg")], "Базз Олдрин", None),
        ([text("Как называется знаменитый снимок восходящей над Луной Земли?")],
         "Восход Земли", [text("Восход Земли"), photo("earthrise.jpg")]),
        ([text("Какая планета на этом снимке?"), photo("saturn.jpg")], "Сатурн", None),
        ([text("Какая планета Солнечной системы самая большая?")], "Юпитер", None),
        ([text("Как звали первого человека, вышедшего в открытый космос?")], "Алексей Леонов", None),
    ]),
    ("Города Европы", [
        ([text("Столица Польши.")], "Варшава", None),
        ([text("В каком городе находится Колизей?")], "Рим", None),
        ([text("Какой город разделяет пролив Босфор?")], "Стамбул", None),
        ([text("В каком городе находится музей Прадо?")], "Мадрид", None),
        ([text("Какой город был столицей Португалии до Лиссабона?")], "Коимбра", None),
    ]),
    ("Литература и кино", [
        ([text("Имя главного героя первой книги о Хогвартсе.")], "Гарри Поттер", None),
        ([text("Кто написал роман «1984»?")], "Джордж Оруэлл", None),
        ([text("Как называется страна хоббитов у Толкина?")], "Шир", None),
        ([text("Назовите имя режиссёра фильма «Интерстеллар».")], "Кристофер Нолан", None),
        ([text("Кто написал роман «Мастер и Маргарита»?")], "Михаил Булгаков", None),
    ])
]
pkg = ET.Element(f"{{{NS}}}package", {"name":"Вечер викторин", "version":"5",
    "id":"a6f00000-0000-4000-8000-000000000022","language":"ru-RU"})
round_themes = ele(ele(ele(pkg,"rounds"),"round",{"name":"Разминка"}),"themes")
for title, questions in themes:
    qs = ele(ele(round_themes,"theme",{"name":title}),"questions")
    for number,(prompt,answer,reveal) in enumerate(questions,1):
        q = ele(qs,"question",{"price":str(number*100)})
        params=ele(q,"params")
        for role,items in (("question",prompt),("answer",reveal)):
            if not items: continue
            p=ele(params,"param",{"name":role,"type":"content"})
            for idx,(kind,value) in enumerate(items):
                attrs={} if kind=="text" else {"type":kind,"isRef":"True"}
                if idx<len(items)-1: attrs["waitForFinish"]="False"
                ele(p,"item",attrs,value)
        ele(ele(q,"right"),"answer",text=answer)
types = b'<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="si/xml" /><Default Extension="jpg" ContentType="image/jpeg" /></Types>'
entries = {"content.xml":ET.tostring(pkg,encoding="utf-8",xml_declaration=True),"[Content_Types].xml":types}
for name in ("moon.jpg","earthrise.jpg","saturn.jpg"):
    entries["Images/"+name]=(ROOT/name).read_bytes()
with ZipFile(sys.argv[1],"w",compression=ZIP_DEFLATED) as z:
    for name,value in sorted(entries.items()):
        info=ZipInfo(name,(2020,1,1,0,0,0)); info.compress_type=ZIP_DEFLATED; z.writestr(info,value)

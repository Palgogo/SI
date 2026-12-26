#!/usr/bin/env python3
"""Create reproducible browser test archives from original repository fixtures."""
from pathlib import Path
from zipfile import ZipFile, ZipInfo, ZIP_DEFLATED
import sys

ROOT=Path(__file__).resolve().parents[2]
OUT=Path(sys.argv[1]).resolve()
OUT.mkdir(parents=True,exist_ok=True)
def write(name,xml,extra=None):
    with ZipFile(OUT/name,'w',compression=ZIP_DEFLATED) as z:
        for path, data in [('content.xml',xml.encode()),('[Content_Types].xml',(ROOT/'rust/fixtures/minimal-text/[Content_Types].xml').read_bytes())]+(extra or []):
            info=ZipInfo(path,date_time=(1980,1,1,0,0,0));info.compress_type=ZIP_DEFLATED;z.writestr(info,data)

def fixture(name): return (ROOT/'rust/fixtures'/name/'content.xml').read_text()
demo=fixture('host-text');write('host-text.siq',demo)
write('minimal-text.siq',fixture('minimal-text'))
write('final-round.siq',fixture('final-round'))
write('special.siq',demo.replace('price="100"','price="100" type="stake"'))
write('media.siq',demo,[('Images/unused.png',b'fixture')])
write('multi.siq',demo.replace('</item></param>','</item><item>Next item</item></param>'))
write('escaped.siq',demo.replace('What is 2 plus 2?','&lt;img src=x onerror=alert(1)&gt;'))
(OUT/'broken.siq').write_bytes(b'Not a ZIP file')
with (OUT/'oversized.siq').open('wb') as file:file.truncate(8*1024*1024+1)

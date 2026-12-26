#!/usr/bin/env python3
"""Build original color test pattern media and attributed NASA lunar photo SIQ."""
from pathlib import Path
import subprocess
import sys
import hashlib
import json
from zipfile import ZipFile, ZipInfo, ZIP_DEFLATED

source=Path(__file__).resolve().parent
output=Path(sys.argv[1]).resolve()
output.mkdir(parents=True,exist_ok=True)
assets=output/"assets"
assets.mkdir(exist_ok=True)
# Long actual decoded clip leaves ample time for two manual judgements
# without conflating EOS with accidental playback restart.
for path,args in [(assets/"test-bars.mp4",["-t","45","-c:v","libx264","-pix_fmt","yuv420p","-g","15","-movflags","+faststart"]),
                  (assets/"answer-bars.png",["-frames:v","1","-c:v","png"])]:
    subprocess.run(["ffmpeg","-hide_banner","-loglevel","error","-y","-f","lavfi","-i",
                    "smptebars=size=160x96:rate=15","-map_metadata","-1","-fflags","+bitexact",
                    "-threads","1",*args,str(path)],check=True)
moon=source.parent/"photo-quiz"/"moon.jpg"
(assets/"moon.jpg").write_bytes(moon.read_bytes())
types=b'<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="si/xml" /><Default Extension="png" ContentType="image/png" /><Default Extension="jpg" ContentType="image/jpeg" /><Default Extension="mp4" ContentType="video/mp4" /></Types>'
entries={"content.xml":(source/"content.xml").read_bytes(),"[Content_Types].xml":types,
         "Video/test-bars.mp4":(assets/"test-bars.mp4").read_bytes(),
         "Images/answer-bars.png":(assets/"answer-bars.png").read_bytes(),
         "Images/moon.jpg":(assets/"moon.jpg").read_bytes()}
with ZipFile(output/"integrated-night.siq","w",compression=ZIP_DEFLATED) as z:
    for name,value in sorted(entries.items()):
        info=ZipInfo(name,(2020,1,1,0,0,0)); info.compress_type=ZIP_DEFLATED
        z.writestr(info,value)
(output/"manifest.json").write_text(json.dumps({name:hashlib.sha256(value).hexdigest() for name,value in entries.items()},indent=2))

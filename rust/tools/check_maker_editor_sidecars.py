import os,subprocess,tempfile,time,urllib.request,json,zipfile,hashlib,argparse
from pathlib import Path
from playwright.sync_api import sync_playwright
from lxml import etree as E
parser=argparse.ArgumentParser(description='Neutral actual SIGameMaker browser roundtrip for editor sidecar preservation')
parser.add_argument('--maker',type=Path,required=True,help='Exact SIGameMaker self-hosted checkout directory')
parser.add_argument('--cli',type=Path,required=True)
parser.add_argument('--xsd',type=Path,required=True)
parser.add_argument('--chromium',type=Path,required=True)
args=parser.parse_args()
cli=args.cli.resolve(); schema=E.XMLSchema(E.parse(str(args.xsd)))
with tempfile.TemporaryDirectory() as td:
  data=Path(td)
  env={**os.environ,'DATA_DIR':td,'PORT':'18887','HOST':'127.0.0.1'}
  p=subprocess.Popen(['node','server.mjs'],cwd=args.maker,env=env,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
  try:
    for _ in range(100):
      try:urllib.request.urlopen('http://127.0.0.1:18887',timeout=.5);break
      except:time.sleep(.1)
    else: raise RuntimeError('server failed')
    with sync_playwright() as pw:
      b=pw.chromium.launch(executable_path=str(args.chromium),headless=True,args=['--no-sandbox','--disable-dev-shm-usage'])
      page=b.new_page()
      errors=[];page.on('pageerror',lambda e:errors.append(str(e)))
      page.goto('http://127.0.0.1:18887')
      src=page.evaluate("""async() => {
        const {initial,question,step,uid}=await import('/model.js');
        const {exportSIQ}=await import('/siq.js');
        const {newQuestionPrice}=await import('/pricing.js');
        const p=initial(false); p.name='Neutral editor metadata';p.pricing={basePrice:140,priceStep:35,questions:3,multiplyPrices:false};
        const png=Uint8Array.from(atob('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVQIHWP4z8DwHwAFgAI/ScLttAAAAABJRU5ErkJggg=='),c=>c.charCodeAt(0));
        const media=new Map([['neutral-image',new Blob([png],{type:'image/png'})]]);
        const mk=(name,price,point=false)=>{const q=question(price,'Question '+name,'Answer '+name);
          q.steps=[step('text','Question '+name),{...step('image'),mediaId:'neutral-image',filename:'neutral.png',caption:'Caption '+name,duration:9},step('answer'),{...step('image'),mediaId:'neutral-image',filename:'neutral.png',caption:'Reveal '+name,duration:8}];
          q.revealMode='custom'; if(point){q.answerType='point';q.pointDeviation=.1;q.steps[1].point={x:.4,y:.5,ratio:1}};return q};
        p.rounds=[{id:uid(),name:'Original first',type:'standard',priceMultiplier:null,themes:[{id:uid(),name:'A',questions:[mk('A1',140),mk('A2',175,true)]},{id:uid(),name:'B',questions:[mk('B1',140)]}]},
        {id:uid(),name:'Original break',type:'interlude',questionPrice:175,priceMultiplier:null,themes:[{id:uid(),name:'Break',questions:[mk('Break',175)]}]}];
        const blob=await exportSIQ(p,media);return Array.from(blob);
      }""")
      source=data/'source.siq';source.write_bytes(bytes(src));orig=hashlib.sha256(source.read_bytes()).hexdigest()
      plan={'schema_version':1,'name':'Neutral selected','editor_metadata':{'mode':'preserve'},'sources':{'a':{'path':str(source),'sha256':orig}},'rounds':[{'name':'Renamed break','take':[{'source':'a','round':2}]},{'name':'Renamed first','take':[{'source':'a','round':1,'themes':[2,1]}]}]}
      path=data/'plan.json';path.write_text(json.dumps(plan));out=data/'output.siq'
      dry=json.loads(subprocess.check_output([cli,'plan',path,'--json']));print('DRY',dry['editor_metadata'])
      result=json.loads(subprocess.check_output([cli,'compose','--plan',path,'--output',out,'--json']));assert result['editor_metadata']==dry['editor_metadata']
      assert orig==hashlib.sha256(source.read_bytes()).hexdigest()
      def projection(path):
        with zipfile.ZipFile(path) as z:
          assert z.testzip() is None
          xml=E.fromstring(z.read('content.xml'));schema.assertValid(xml)
          ns={'s':xml.nsmap[None]}
          for item in xml.xpath('.//s:item[@isRef="True"]',namespaces=ns):
            item.text=hashlib.sha256(z.read('Images/'+item.text)).hexdigest()
          return {t.get('name'):[E.tostring(q,method='c14n') for q in t.xpath('./s:questions/s:question',namespaces=ns)] for t in xml.xpath('.//s:theme',namespaces=ns)},[hashlib.sha256(z.read(n)).hexdigest() for n in z.namelist() if n.startswith('Images/')]
      assert projection(source)==projection(out)
      parsed=page.evaluate("""async(bytes)=>{const {importSIQ,exportSIQ}=await import('/siq.js');const {newQuestionPrice}=await import('/pricing.js');const {pack:p,media}=importSIQ(new Uint8Array(bytes));return {prices:p.rounds.map(r=>[newQuestionPrice(p,r,0),newQuestionPrice(p,r,1),r.type,r.name]),captions:p.rounds.flatMap(r=>r.themes).flatMap(t=>t.questions).map(q=>q.steps.filter(s=>s.caption).map(s=>[s.caption,s.duration,!!s.point])),exported:Array.from(await exportSIQ(p,media))}}""",list(out.read_bytes()))
      print('REOPEN',parsed['prices'],parsed['captions'])
      assert parsed['prices']==[[175,175,'interlude','Renamed break'],[140,175,'standard','Renamed first']]
      assert parsed['captions']==[[['Caption Break',9,False],['Reveal Break',8,False]],[['Caption B1',9,False],['Reveal B1',8,False]],[['Caption A1',9,False],['Reveal A1',8,False]],[['Caption A2',9,True],['Reveal A2',8,False]]]
      reopened=data/'reopened.siq';reopened.write_bytes(bytes(parsed['exported']))
      assert projection(reopened)==projection(out)
      assert not errors,errors
      print('PASS actual Maker browser export→CLI compose→Maker reopen/re-export; 4 questions, 8 captions including point; XML/media unchanged, XSD valid, new-cell pricing preserved')
      b.close()
  finally:p.terminate();p.wait(timeout=5)

import base64,re,struct,subprocess,pathlib,sys
here=pathlib.Path(__file__).parent.resolve(); K='#111114'
notch='M7 0Q17 0 19 9Q21 21 34 21H66Q79 21 81 9Q83 0 93 0Z'
def svg(color):
    face='url(#sky)' if color else '#fff'
    edge=f'<rect width="100" height="100" rx="25" fill="none" stroke="{K}" stroke-width="5"/>'
    box='-2.5 -2.5 105 105'
    return f'''<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="{box}"><defs><clipPath id="shape"><rect width="100" height="100" rx="25"/></clipPath><linearGradient id="sky" x1="0" y1="0" x2="1" y2="1"><stop stop-color="#8fb4ff"/><stop offset=".55" stop-color="#c79bf2"/><stop offset="1" stop-color="#ffb39c"/></linearGradient></defs><g clip-path="url(#shape)"><rect width="100" height="100" fill="{face}"/><path d="{notch}" fill="{K}"/><rect x="21" y="43" width="16" height="33" rx="8" fill="{K}"/><rect x="63" y="43" width="16" height="33" rx="8" fill="{K}"/></g>{edge}</svg>'''
sizes=[16,20,24,32,40,48,64,128,256,1024]
page='<!doctype html><body><script>(async()=>{const S='+repr([svg(True),svg(False)])+',N='+repr(sizes)+''';for(const [i,s] of S.entries()){const m=new Image();m.src='data:image/svg+xml;base64,'+btoa(s);await m.decode();for(const n of N){const c=document.createElement('canvas');c.width=c.height=n;c.getContext('2d').drawImage(m,0,0,n,n);const p=document.createElement('p');p.textContent=i+':'+n+':'+c.toDataURL();document.body.append(p)}}})()</script>'''
tmp=pathlib.Path(sys.argv[1]); (tmp/'p.html').write_text(page,encoding='utf-8')
dom=subprocess.run([r'C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe','--headless=new','--disable-gpu',f'--user-data-dir={tmp/"edge"}','--virtual-time-budget=5000','--dump-dom',(tmp/'p.html').as_uri()],capture_output=True,text=True).stdout
got={(int(i),int(n)):base64.b64decode(d) for i,n,d in re.findall(r'(\d):(\d+):data:image/png;base64,([A-Za-z0-9+/=]+)',dom)}
assert len(got)==20,len(got)
for i,name in enumerate(['vibeland','vibeland-plain']):
    (here/f'{name}.svg').write_text(svg(i==0),encoding='utf-8'); (here/f'{name}.png').write_bytes(got[i,1024])
    pics=[(n,got[i,n]) for n in sizes if n<=256]; at=6+16*len(pics); head=struct.pack('<HHH',0,1,len(pics)); body=b''
    for n,d in pics: head+=struct.pack('<BBBBHHII',n%256,n%256,0,0,1,32,len(d),at+len(body)); body+=d
    (here/f'{name}.ico').write_bytes(head+body)
(here/'look.html').write_text('<!doctype html><style>body{margin:0;width:1100px;display:flex}div{width:550px;height:420px;display:flex;flex-wrap:wrap;gap:22px;align-items:center;align-content:center;justify-content:center}.k{background:#17171b}.l{background:#fff}</style>'+''.join(f'<div class={c}>'+''.join(f'<img src="{n}.png" width=200>' for n in ['vibeland','vibeland-plain'])+''.join(f'<img src="data:image/png;base64,{base64.b64encode(got[i,n]).decode()}">' for i in (0,1) for n in (64,48,32,24,16))+'</div>' for c in 'lk'),encoding='utf-8')

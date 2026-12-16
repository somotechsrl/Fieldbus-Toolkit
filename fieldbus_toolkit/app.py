import argparse,csv,io,json,os,pathlib,secrets,sys,threading,time,urllib.parse,webbrowser,sqlite3,subprocess
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from .config import catalog,normalize
from .jobs import Jobs
from .store import Store
from .adapters import ports,verify as verify_adapter
from . import __version__
ROOT=pathlib.Path(__file__).resolve().parent


def serve(open_browser=True,port=0,store_path=None):
 os.umask(0o077);jobs=Jobs();store=Store(store_path);token=secrets.token_urlsafe(32)
 class Handler(BaseHTTPRequestHandler):
  def log_message(self,*args):pass
  def send(self,data,status=200,content='application/json'):
   raw=json.dumps(data,ensure_ascii=False).encode() if content=='application/json' else (data.encode() if isinstance(data,str) else data)
   self.send_response(status);self.send_header('Content-Type',content+'; charset=utf-8');self.send_header('Content-Length',str(len(raw)));self.send_header('Cache-Control','no-store');self.send_header('X-Content-Type-Options','nosniff');self.send_header('X-Frame-Options','DENY');self.send_header('Referrer-Policy','no-referrer');self.end_headers();self.wfile.write(raw)
  def authorized(self):
   return self.headers.get('Host')==f'127.0.0.1:{self.server.server_port}' and secrets.compare_digest(self.headers.get('X-Toolkit-Token',''),token) and self.headers.get('Origin',f'http://127.0.0.1:{self.server.server_port}')==f'http://127.0.0.1:{self.server.server_port}'
  def do_GET(self):
   try:
    path=urllib.parse.urlsplit(self.path);query=urllib.parse.parse_qs(path.query)
    if path.path in ('/','/app.js','/style.css'):
     filename={'/':'index.html','/app.js':'app.js','/style.css':'style.css'}[path.path];content={'index.html':'text/html','app.js':'text/javascript','style.css':'text/css'}[filename];self.send((ROOT/'web'/filename).read_bytes(),content=content);return
    if not self.authorized():self.send({'error':'Sessione locale non valida'},403);return
    if path.path=='/api/catalog':self.send({'drivers':catalog(),'version':__version__})
    elif path.path=='/api/ports':self.send({'ports':ports()})
    elif path.path=='/api/state':self.send(jobs.snapshot(int(query.get('cursor',['0'])[0])))
    elif path.path=='/api/profiles':self.send({'profiles':store.list()})
    elif path.path=='/api/profile':self.send(store.get(int(query['id'][0])))
    elif path.path=='/api/export':
     output=io.StringIO();writer=csv.writer(output);writer.writerow(['Indirizzo','Campo','Valore','Unità','Errore'])
     def safe(v):
      if isinstance(v,(int,float)):return v
      text=str(v if v is not None else '')
      return "'"+text if text.lstrip(' \t\r\n').startswith(('=','+','-','@')) else text
     for result in jobs.all_events():
      if result.get('kind')=='result':
       for value in result['values'] or [{'field':'','value':'','unit':''}]:writer.writerow([safe(result['unit']),safe(value['field']),safe(value['value']),safe(value.get('unit','')),safe(result.get('error',''))])
     self.send('\ufeff'+output.getvalue(),content='text/csv')
    elif path.path=='/api/log':self.send('\n'.join(json.dumps(e,ensure_ascii=False) for e in jobs.all_events()),content='text/plain')
    else:self.send({'error':'Percorso non trovato'},404)
   except (ValueError,KeyError,OSError,sqlite3.Error,subprocess.SubprocessError) as error:self.send({'error':str(error)},400)
  def do_POST(self):
   if not self.authorized():self.send({'error':'Sessione locale non valida'},403);return
   try:
    size=int(self.headers.get('Content-Length','0'))
    if not 0<size<=65536:raise ValueError('Dimensione richiesta non valida')
    if self.headers.get('Content-Type')!='application/json':raise ValueError('Formato richiesta non valido')
    data=json.loads(self.rfile.read(size))
    if not isinstance(data,dict):raise ValueError('Richiesta JSON non valida')
    path=urllib.parse.urlsplit(self.path).path
    if path=='/api/start':
     c=normalize(data)
     verify_adapter(c,required=True)
     self.send({'job':jobs.start(c)})
    elif path=='/api/stop':jobs.stop();self.send({'ok':True})
    elif path=='/api/save':self.send({'id':store.save(data['name'],data['config'])})
    elif path=='/api/delete':store.delete(data['id']);self.send({'ok':True})
    elif path=='/api/shutdown':
     jobs.stop();self.send({'ok':True});threading.Thread(target=self.server.shutdown,daemon=True).start()
    else:self.send({'error':'Percorso non trovato'},404)
   except (ValueError,KeyError,OSError,sqlite3.Error,subprocess.SubprocessError) as error:self.send({'error':str(error)},400)
 server=ThreadingHTTPServer(('127.0.0.1',port),Handler);url=f'http://127.0.0.1:{server.server_port}/#'+token
 if open_browser:threading.Timer(.5,lambda:webbrowser.open(url)).start()
 else:print('READY '+url,flush=True)
 try:server.serve_forever()
 except KeyboardInterrupt:pass
 finally:jobs.stop();server.server_close()

def main():
 if '--worker' in sys.argv:
  from .worker import run,emit
  try:run(json.loads(sys.stdin.readline()))
  except Exception as error:emit('error',message=str(error));sys.exit(1)
  return
 p=argparse.ArgumentParser(description='Fieldbus Toolkit — diagnostica locale USB/RS485');p.add_argument('--version',action='version',version=__version__);p.add_argument('--no-browser',action='store_true');p.add_argument('--port',type=int,default=0);p.add_argument('--self-test',action='store_true');a=p.parse_args()
 if a.self_test:
  import tempfile
  from .config import catalog
  with tempfile.TemporaryDirectory() as folder:
   s=Store(pathlib.Path(folder)/'profiles.sqlite3');i=s.save('Test',{'driver':'aurora-proprietary','device':'COM1','units':'1-3'});assert s.get(i)['units']=='1,2,3';assert len(catalog())>=60
  print('Fieldbus Toolkit self-test OK');return
 serve(not a.no_browser,a.port)

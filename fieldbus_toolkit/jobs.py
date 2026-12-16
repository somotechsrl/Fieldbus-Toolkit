import json,os,pathlib,signal,subprocess,sys,threading,time
from .config import normalize
from .process_tree import ProcessTree
from .paths import native_dir

class Jobs:
 def __init__(self):self.lock=threading.RLock();self.process=None;self.events=[];self.sequence=0;self.state='idle';self.message='Pronto';self.current=0;self.reader=None;self.cancelled=False;self.current_config=None
 def event(self,data):
  with self.lock:
   self.sequence+=1;self.events.append({'seq':self.sequence,**data});self.events=self.events[-4000:]
 def start(self,data):
  c=normalize(data)
  with self.lock:
   if self.state=='running':raise ValueError('Un test è già in corso')
   if self.reader and self.reader.is_alive():raise ValueError('Attendere il rilascio della porta')
   self.current_config=dict(c);self.current+=1;self.events=[];self.sequence=0;self.cancelled=False;self.state='running';self.message='Test in corso';job=self.current
   env=dict(os.environ);native=native_dir();env['PATH']=str(native)+os.pathsep+env.get('PATH','');env['LD_LIBRARY_PATH']=str(native)+os.pathsep+env.get('LD_LIBRARY_PATH','')
   if getattr(sys,'frozen',False):command=[sys.executable,'--worker']
   else:
    executable=pathlib.Path(sys.executable)
    if os.name=='nt':executable=executable.with_name('python.exe')
    command=[str(executable),'-m','fieldbus_toolkit.worker']
   try:
    self.process=subprocess.Popen(command,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.STDOUT,text=True,encoding='utf-8',errors='replace',env=env,start_new_session=os.name!='nt',creationflags=(subprocess.CREATE_NEW_PROCESS_GROUP|subprocess.CREATE_NO_WINDOW) if os.name=='nt' else 0)
    # Assign Windows Job Object before sending configuration: the worker is
    # still waiting for stdin and cannot yet open a port or start a helper.
    self.process._fieldbus_tree=ProcessTree(self.process)
    self.process.stdin.write(json.dumps(c)+'\n');self.process.stdin.close()
    self.reader=threading.Thread(target=self._read,args=(self.process,c['budget_s'],job),daemon=True);self.reader.start();return job
   except Exception as error:
    if self.process and self.process.poll() is None:self.process.kill();self.process.wait(timeout=3)
    if self.process:
     if hasattr(self.process,'_fieldbus_tree'):self.process._fieldbus_tree.close()
     if self.process.stdin and not self.process.stdin.closed:self.process.stdin.close()
     if self.process.stdout:self.process.stdout.close()
    self.state='error';self.message='Test non avviato: '+str(error);raise ValueError(self.message) from None
 def _terminate(self,process):process._fieldbus_tree.terminate()

 def _read(self,process,budget,job):
  expired=threading.Event()
  def deadline():expired.set();self._terminate(process)
  timer=threading.Timer(budget,deadline);timer.start()
  try:
   for line in process.stdout:
    try:event=json.loads(line)
    except ValueError:event={'kind':'log','message':line.rstrip()[:1000]}
    if isinstance(event,dict):self.event(event)
   code=process.wait();timer.cancel()
   with self.lock:
    if self.cancelled:self.state='cancelled';self.message='Test interrotto; porta rilasciata'
    elif expired.is_set():self.state='timeout';self.message='Tempo massimo raggiunto; porta rilasciata. Dati parziali conservati.'
    elif code or any(e.get('kind')=='error' or e.get('error') for e in self.events):self.state='error';self.message='Test terminato con errori; consultare risultati e log'
    else:self.state='done';self.message='Test completato; porta rilasciata'
  finally:
   timer.cancel();process.stdout.close()
   process._fieldbus_tree.close()
 def stop(self):
  with self.lock:
   if self.state!='running':return
   self.cancelled=True;process=self.process
  self._terminate(process)
 def snapshot(self,cursor=0):
  with self.lock:return {'job':self.current,'config':self.current_config,'state':self.state,'message':self.message,'events':[e for e in self.events if e['seq']>cursor][:200],'cursor':self.sequence,'truncated':bool(self.events and cursor and cursor<self.events[0]['seq']-1)}
 def all_events(self):
  with self.lock:return list(self.events)

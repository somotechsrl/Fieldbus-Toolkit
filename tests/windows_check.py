"""Run with the bundled Windows Python, including real Windows child workers."""
import json,pathlib,socket,struct,subprocess,sys,threading,time,urllib.request,urllib.error
base=pathlib.Path(sys.executable).parent.parent
server=subprocess.Popen([sys.executable,str(base/'app/launcher.py'),'--no-browser'],stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True)
try:
 line=server.stdout.readline().strip();assert line.startswith('READY '),(line,server.stderr.read())
 url,token=line[6:].split('/#')
 def api(path,body=None,authenticated=True):
  headers={'X-Toolkit-Token':token if authenticated else 'bad'}
  if body is not None:headers['Content-Type']='application/json'
  request=urllib.request.Request(url+'/api/'+path,data=json.dumps(body).encode() if body is not None else None,headers=headers)
  with urllib.request.urlopen(request,timeout=15) as result:return json.load(result)
 assert len(api('catalog')['drivers'])>=60
 assert 'ports' in api('ports')
 try:api('profiles',authenticated=False);raise AssertionError('Unauthenticated API accepted')
 except urllib.error.HTTPError as error:assert error.code==403
 id=api('save',{'name':'Windows smoke','config':{'driver':'aurora-proprietary','device':'COM12','units':'1-3,13'}})['id']
 assert api('profile?id='+str(id))['units']=='1,2,3,13'
 listener=socket.socket();listener.bind(('127.0.0.1',0));listener.listen()
 def respond():
  conn,_=listener.accept()
  with conn:
   data=conn.recv(1024);pdu=bytes((3,4))+struct.pack('>HH',123,456);conn.sendall(data[:4]+struct.pack('>H',len(pdu)+1)+data[6:7]+pdu)
 thread=threading.Thread(target=respond);thread.start()
 api('start',{'driver':'modbus-generic','transport':'tcp','host':'127.0.0.1','port':listener.getsockname()[1],'units':'1','registers':'10:2','budget_s':10})
 started=time.monotonic()
 while True:
  result=api('state')
  if result['state']!='running':break
  assert time.monotonic()-started<15;time.sleep(.1)
 assert result['state']=='done',result
 rows=[x for x in result['events'] if x['kind']=='result'];assert [x['value'] for x in rows[0]['registers']]==[123,456],result
 thread.join();listener.close()
 # Verify the deadline kills a real Windows worker blocked in a TCP read.
 listener=socket.socket();listener.bind(('127.0.0.1',0));listener.listen()
 def silent():
  conn,_=listener.accept()
  with conn:
   conn.settimeout(8)
   try:
    while conn.recv(1024):pass
   except OSError:pass
 thread=threading.Thread(target=silent);thread.start();started=time.monotonic()
 api('start',{'driver':'modbus-generic','transport':'tcp','host':'127.0.0.1','port':listener.getsockname()[1],'timeout_ms':10000,'budget_s':1})
 while True:
  result=api('state')
  if result['state']!='running':break
  assert time.monotonic()-started<7,result;time.sleep(.1)
 assert result['state']=='timeout' and time.monotonic()-started<7,result
 thread.join(timeout=3);assert not thread.is_alive();listener.close()
 api('shutdown',{});server.wait(timeout=10)
 print('WINDOWS_CHECK_OK: native runtime, SQLite, adapter enumeration, API authorization, TCP worker and shutdown')
finally:
 if server.poll() is None:server.terminate();server.wait(timeout=5)

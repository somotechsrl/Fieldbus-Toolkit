"""Exercise the packaged desktop backend through an enumerated virtual USB node."""
import json,os,pty,select,struct,subprocess,threading,time,urllib.request
from pathlib import Path
binary=Path('/work/build/linux/Fieldbus-Toolkit/Fieldbus-Toolkit')
master,slave=pty.openpty();node=Path('/dev/ttyUSB98');node.symlink_to(os.ttyname(slave));stop=threading.Event()
def emulator():
 buffer=b''
 from fieldbus_core.modbus import ModbusService
 while not stop.is_set():
  if not select.select([master],[],[],.02)[0]:continue
  buffer+=os.read(master,4096)
  while len(buffer)>=8:
   packet,buffer=buffer[:8],buffer[8:];unit,fn,address,count=struct.unpack('>BBHH',packet[:6]);body=bytes((unit,fn,count*2))+b''.join(struct.pack('>H',address+i) for i in range(count));os.write(master,ModbusService._rtu_frame(body))
thread=threading.Thread(target=emulator);thread.start();process=subprocess.Popen([str(binary),'--no-browser'],stdout=subprocess.PIPE,text=True)
try:
 url,token=process.stdout.readline().strip()[6:].split('/#')
 def api(path,body=None):
  headers={'X-Toolkit-Token':token}
  if body is not None:headers['Content-Type']='application/json'
  request=urllib.request.Request(url+'/api/'+path,data=json.dumps(body).encode() if body is not None else None,headers=headers)
  with urllib.request.urlopen(request,timeout=8) as response:return json.load(response)
 port=next(p for p in api('ports')['ports'] if p['device']==str(node));assert port['token']
 cfg=dict(driver='modbus-generic',device=str(node),units='1-3',registers='10:3 20:2',adapter_token=port['token'],adapter_fingerprint=port['fingerprint'],budget_s=5)
 api('start',cfg)
 for _ in range(60):
  data=api('state')
  if data['state']!='running':break
  time.sleep(.1)
 assert data['state']=='done',data
 rows=[e for e in data['events'] if e['kind']=='result'];assert [r['unit'] for r in rows]==[1,2,3],data
 assert all(len(r['registers'])==5 for r in rows)
 api('shutdown',{});process.wait(timeout=5)
 print('FROZEN_USB_OK: actual bundled process, adapter identity, RTU reads on three units and two blocks, clean shutdown')
finally:
 if process.poll() is None:process.terminate();process.wait(timeout=5)
 stop.set();thread.join(2);node.unlink();os.close(master);os.close(slave)

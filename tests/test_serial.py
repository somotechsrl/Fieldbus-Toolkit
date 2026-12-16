"""Real wire requests on PTYs, not mocked application return values."""
import json,os,pathlib,pty,select,struct,subprocess,sys,threading,time,unittest
from fieldbus_core.legacy import _crc_x25
from fieldbus_core.modbus import ModbusService
from fieldbus_toolkit.jobs import Jobs

@unittest.skipIf(os.name=='nt','PTY emulator is a POSIX integration test')
class SerialTest(unittest.TestCase):
 def setUp(self):self.master,self.slave=pty.openpty();self.stop=threading.Event();self.requests=[];self.thread=None
 def tearDown(self):
  self.stop.set()
  if self.thread:self.thread.join(2)
  os.close(self.master);os.close(self.slave)
 def emulator(self,kind):
  def serve():
   buffer=b''
   while not self.stop.is_set():
    if not select.select([self.master],[],[],.02)[0]:continue
    buffer+=os.read(self.master,4096);size=10 if kind.startswith('aurora') else 8
    while len(buffer)>=size:
     request,buffer=buffer[:size],buffer[size:];self.requests.append(request)
     if kind=='silent':continue
     if kind.startswith('aurora'):
      command=request[1]
      if command==50:body=bytes((0,6,2,2,2,0))
      elif command==59:body=bytes((0,6))+struct.pack('>f',230.5)
      elif command==63:body=b'001234'
      elif command==52:body=b'-3M44-'
      else:body=bytes((0,6))+struct.pack('>I',1234)
      frame=body+struct.pack('<H',_crc_x25(body))
      if kind=='aurora-noise':frame=b'\x55\x7e'+request+frame
     else:
      unit,function,address,count=struct.unpack('>BBHH',request[:6]);body=bytes((unit,function,count*2))+b''.join(struct.pack('>H',address+i) for i in range(count));frame=ModbusService._rtu_frame(body)
     os.write(self.master,frame)
  self.thread=threading.Thread(target=serve);self.thread.start()
 def run_worker(self,driver,**extra):
  config=dict(driver=driver,device=os.ttyname(self.slave),units='1-2',timeout_ms=100,registers='10:3',budget_s=2,**extra)
  command=[os.environ['TEST_FROZEN_EXECUTABLE'],'--worker'] if os.environ.get('TEST_FROZEN_EXECUTABLE') else [sys.executable,'-m','fieldbus_toolkit.worker']
  process=subprocess.run(command,input=json.dumps(config)+'\n',text=True,capture_output=True,timeout=5)
  self.assertEqual(process.returncode,0,process.stderr+process.stdout)
  return [json.loads(line) for line in process.stdout.splitlines()]
 def test_aurora_recovers_echo_and_noise_and_keeps_each_address(self):
  self.emulator('aurora-noise');events=self.run_worker('aurora-proprietary');records=[e for e in events if e['kind']=='result']
  self.assertEqual([r['unit'] for r in records],[1,2]);self.assertTrue(all(not r['error'] for r in records))
  self.assertEqual(next(v['value'] for v in records[0]['values'] if v['field']=='Pac'),230.5)
  self.assertTrue(any(e['kind']=='frame' and e['direction']=='RX' for e in events))
 def test_modbus_actual_frame_registers_and_crc(self):
  self.emulator('modbus');events=self.run_worker('modbus-generic');records=[e for e in events if e['kind']=='result']
  self.assertEqual(records[0]['registers'],[{'address':10,'value':10},{'address':11,'value':11},{'address':12,'value':12}]);self.assertTrue(all(not r['error'] for r in records))
  self.assertTrue(all(ModbusService._crc16(p[:-2])==int.from_bytes(p[-2:],'little') for p in self.requests))
 def test_silent_port_is_bounded_and_can_be_reopened(self):
  self.emulator('silent');jobs=Jobs();jobs.start({'driver':'modbus-generic','device':os.ttyname(self.slave),'units':'1-247','timeout_ms':1000,'registers':'0:1','budget_s':1})
  jobs.reader.join(4);self.assertFalse(jobs.reader.is_alive());self.assertEqual(jobs.state,'timeout')
  import serial
  with serial.Serial(os.ttyname(self.slave),exclusive=True):pass
 def test_cancel_releases_port(self):
  self.emulator('silent');jobs=Jobs();jobs.start({'driver':'modbus-generic','device':os.ttyname(self.slave),'timeout_ms':1000,'budget_s':30});time.sleep(.2);jobs.stop();jobs.reader.join(3);self.assertFalse(jobs.reader.is_alive());self.assertEqual(jobs.state,'cancelled')
if __name__=='__main__':unittest.main()

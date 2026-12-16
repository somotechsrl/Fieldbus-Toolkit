import json,os,pty,select,socket,struct,subprocess,sys,threading,unittest,functools
from fieldbus_core.legacy import REFUSOL_MAP

class TransportTest(unittest.TestCase):
 def worker(self,**params):
  c=dict(driver='modbus-generic',units='7',registers='10:3',timeout_ms=300,budget_s=3);c.update(params)
  p=subprocess.run([sys.executable,'-m','fieldbus_toolkit.worker'],input=json.dumps(c)+'\n',text=True,capture_output=True,timeout=5)
  self.assertEqual(p.returncode,0,p.stderr+p.stdout);events=[json.loads(line) for line in p.stdout.splitlines()];results=[e for e in events if e['kind']=='result'];self.assertTrue(results,events);self.assertFalse(results[0]['error'],events);return events,results
 def test_tcp_read_functions_and_wire_trace(self):
  for function in (1,2,3,4):
   with self.subTest(function=function):
    listener=socket.socket();listener.bind(('127.0.0.1',0));listener.listen();frames=[]
    def respond():
     conn,_=listener.accept()
     with conn:
      packet=conn.recv(1024);frames.append(packet);unit,fn,address,count=struct.unpack('>BBHH',packet[6:12]);payload=bytes([0x05]) if fn<3 else struct.pack('>HHH',10,11,12);pdu=bytes([fn,len(payload)])+payload;conn.sendall(packet[:4]+struct.pack('>H',len(pdu)+1)+bytes([unit])+pdu)
    thread=threading.Thread(target=respond);thread.start()
    try:
     events,results=self.worker(transport='tcp',host='127.0.0.1',port=listener.getsockname()[1],function=function)
     self.assertEqual(frames[0][7],function);self.assertTrue(any(e.get('direction')=='TX' for e in events))
     self.assertEqual([r['value'] for r in results[0]['registers']],[True,False,True] if function<3 else [10,11,12])
    finally:thread.join(2);listener.close()
 @unittest.skipIf(os.name=='nt','POSIX PTY')
 def test_ascii_lrc_and_refusol_8e1(self):
  for protocol in ('ascii','refusol'):
   with self.subTest(protocol=protocol):
    master,slave=pty.openpty();stop=threading.Event();requests=[]
    def respond():
     buffer=b''
     while not stop.is_set():
      if not select.select([master],[],[],.02)[0]:continue
      buffer+=os.read(master,4096)
      while (b'\r\n' in buffer if protocol=='ascii' else len(buffer)>=24):
       if protocol=='ascii':
        frame,buffer=buffer.split(b'\r\n',1);packet=bytes.fromhex(frame[1:].decode());requests.append(packet);self.assertEqual(sum(packet)&255,0);body=bytes((7,3,6))+struct.pack('>HHH',10,11,12);response=b':'+(body+bytes([(-sum(body))&255])).hex().upper().encode()+b'\r\n'
       else:
        packet,buffer=buffer[:24],buffer[24:];requests.append(packet);pke,index=struct.unpack('>HH',packet[3:7]);pnu=pke&0xfff;kind=next(row[3] for row in REFUSOL_MAP if row[0]==pnu and row[1]==index);raw=struct.pack('>f' if kind=='f' else '>i',100);body=packet[:7]+raw+bytes(12);response=body+bytes([functools.reduce(int.__xor__,body)])
       os.write(master,response)
    thread=threading.Thread(target=respond);thread.start()
    try:
     if protocol=='ascii':events,results=self.worker(transport='ascii',device=os.ttyname(slave),function=3)
     else:events,results=self.worker(driver='refusol-default',transport='rtu',device=os.ttyname(slave),units='0',parity='E')
     self.assertTrue(requests);self.assertTrue(results[0]['values'])
    finally:stop.set();thread.join(2);os.close(master);os.close(slave)
if __name__=='__main__':unittest.main()

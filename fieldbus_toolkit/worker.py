"""One disposable worker per test: serial handles belong only to this process."""
import asyncio,json,math,os,pathlib,struct,sys,time
from .config import catalog,normalize
from .adapters import verify as verify_adapter
from .paths import sma_helper
from .diagnostics import describe_errors

# Worker IPC is UTF-8 even when the Windows console locale is different.
for stream in (sys.stdout,sys.stderr):
 if stream is not None and hasattr(stream,"reconfigure"):stream.reconfigure(encoding="utf-8",errors="replace")

def clean(value):
 if isinstance(value,float) and not math.isfinite(value):return None
 if isinstance(value,dict):return {str(k):clean(v) for k,v in value.items()}
 if isinstance(value,(list,tuple)):return [clean(v) for v in value]
 return value

def emit(kind,**values):
 if kind=='result' and values.get('error'):
  values['diagnostics']=describe_errors(values.pop('error_details',[{'message':values['error']}]))
 print(json.dumps(clean({'kind':kind,**values}),ensure_ascii=False,allow_nan=False),flush=True)

class Wire:
 def __init__(self):self.rx=bytearray();self.started=time.monotonic();self.total=0
 def flush(self):
  if self.rx:self.packet(False,bytes(self.rx));self.rx.clear()
 def packet(self,tx,data):
  self.total+=len(data)
  if self.total<1024*1024:emit('frame',direction='TX' if tx else 'RX',elapsed_ms=round((time.monotonic()-self.started)*1000,2),hex=data[:4096].hex(' ').upper())
 def trace(self,tx,data):
  self.flush();self.packet(tx,data);return data

def decode(driver,registers):
 result=[]
 for field in driver.get('modbus',{}).get('decoder',{}).get('fields',[]):
  addresses=field['regs']
  if not all(a in registers for a in addresses):continue
  words=[registers[a] for a in addresses];typ=field.get('type','unsigned')
  if typ=='string':value=b''.join(struct.pack('>H',v) for v in words).decode('ascii','replace').strip('\0 ')
  else:
   value=0
   for word in words:value=(value<<16)|word
   value*=field.get('factor',1)
  result.append({'field':field.get('output') or field['name'],'value':value,'unit':field.get('unit') or ''})
 return result

def run(config):
 import serial
 from fieldbus_core import legacy,modbus
 from pymodbus.client import ModbusSerialClient,ModbusTcpClient
 from pymodbus import FramerType
 c=normalize(config);verify_adapter(c);driver=next(x for x in catalog() if x['name']==c['driver']);wire=Wire();original_serial=serial.Serial
 class TracedSerial(original_serial):
  def __init__(self,*args,**kwargs):
   if os.name!='nt':kwargs['exclusive']=True
   verify_adapter(c)
   super().__init__(*args,**kwargs)
   if c['rts']!='auto':self.rts=c['rts']=='on'
   if c['dtr']!='auto':self.dtr=c['dtr']=='on'
  def write(self,data):wire.flush();wire.packet(True,bytes(data));return super().write(data)
  def read(self,count=1):
   data=super().read(count);wire.rx.extend(data)
   if len(wire.rx)>4096:wire.flush()
   return data
  def close(self):wire.flush();return super().close()
 serial.Serial=TracedSerial
 original_exchange=legacy._aurora_exchange
 def exchange(*args,**kwargs):
  for attempt in range(c['retries']+1):
   try:return original_exchange(*args,**kwargs)
   except (ValueError,TimeoutError):
    if attempt==c['retries']:raise
    time.sleep(c['retry_delay_ms']/1000)
 legacy._aurora_exchange=exchange
 protocol=driver.get('legacy',{}).get('protocol');timeout=c['timeout_ms']/1000
 if protocol:
  if protocol in ('smanet','smadata'):
   helper=sma_helper();os.environ['PATH']=str(helper.parent)+os.pathsep+os.environ.get('PATH','')
   # Official YASDI transport (bundled).
   emit('capabilities',raw_trace=False)
   emit('log',message='SMA tramite YASDI: la libreria non espone una traccia TX/RX dei singoli byte.')
   sma_device=('\\\\.\\'+c['device']) if os.name=='nt' and c['device'].upper().startswith('COM') else c['device']
   lock_fd=None
   try:
    if os.name!='nt':
     import fcntl
     lock_fd=os.open(c['device'],os.O_RDWR|os.O_NOCTTY|os.O_NONBLOCK);fcntl.flock(lock_fd,fcntl.LOCK_EX|fcntl.LOCK_NB)
    records=asyncio.run(legacy.poll_legacy(protocol,[[sma_device,c['baudrate'],c['expected'],c['retries']+1,c['retry_delay_ms'],timeout]],timeout))
   finally:
    if lock_fd is not None:os.close(lock_fd)
  else:
   records=[]
   for unit in map(int,c['units'].split(',')):
    row=[c['device'],c['baudrate'],unit,timeout] if protocol=='aurora' else ['rtu',c['device'],c['baudrate'],unit,timeout]
    for attempt in range(c['retries']+1 if protocol=='refusol' else 1):
     current=asyncio.run(legacy.poll_legacy(protocol,[row],timeout))
     if not any(r.get('error') for r in current):break
     if attempt<c['retries']:time.sleep(c['retry_delay_ms']/1000)
    wire.flush();records.extend(current)
    for record in current:emit('result',unit=unit,values=[{'field':k,'value':v,'unit':''} for k,v in record.get('values',{}).items()],error='\n'.join(record.get('errors',[])) or record.get('error',''),registers=[])
  if protocol in ('smanet','smadata'):
   for record in records:emit('result',unit=record.get('BUS','SMA'),values=[{'field':k,'value':v,'unit':''} for k,v in record.get('values',{}).items()],error='\n'.join(record.get('errors',[])) or record.get('error',''),registers=[])
  wire.flush();return
 service=modbus.ModbusService({'timeout':timeout})
 from fieldbus_core.modbus import coalesce_register_blocks
 blocks=coalesce_register_blocks(c['registers'])
 for unit in map(int,c['units'].split(',')):
  words={};errors=[];error_details=[];client=None
  try:
   if c['transport']!='rtu' or c['function'] in (1,2):
    if c['transport']=='tcp':client=ModbusTcpClient(c['host'],port=c['port'],timeout=timeout,retries=0,trace_packet=wire.trace)
    else:client=ModbusSerialClient(c['device'],baudrate=c['baudrate'],bytesize=c['bits'],parity=c['parity'],stopbits=c['stopbits'],timeout=timeout,retries=0,framer=FramerType.ASCII if c['transport']=='ascii' else FramerType.RTU,trace_packet=None)
    if not client.connect():raise RuntimeError('Connessione non riuscita')
   for block in blocks:
    address,count=block['address'],block['count'];last=None
    for attempt in range(c['retries']+1):
     try:
      if client:
       fn={1:client.read_coils,2:client.read_discrete_inputs,3:client.read_holding_registers,4:client.read_input_registers}[c['function']]
       response=fn(address,count=count,device_id=unit)
       if response.isError():raise RuntimeError(str(response))
       values=(response.bits if c['function'] in (1,2) else response.registers)[:count]
      else:
       response=asyncio.run(service.read({'transport':'rtu','device':c['device'],'baudrate':c['baudrate'],'bytesize':c['bits'],'parity':c['parity'],'stopbits':c['stopbits'],'timeout':timeout,'function':c['function'],'address':address,'count':count,'unit':unit}));values=response['values']
      if len(values)!=count:raise RuntimeError(f'Quantità risposta {len(values)}, attesi {count}')
      words.update({address+i:v for i,v in enumerate(values)});last=None;break
     except Exception as error:
      last=str(error)
      if attempt<c['retries']:time.sleep(c['retry_delay_ms']/1000)
    if last:
     errors.append(f'Registro {address}, quantità {count}: {last}');error_details.append({'address':address,'count':count,'message':last})
  except Exception as error:
   errors.append(str(error));error_details.append({'message':str(error)})
  finally:
   if client:client.close()
  wire.flush();decoded=decode(driver,words) if c['function']==driver.get('modbus',{}).get('function',3) else []
  if not decoded:decoded=[{'field':str(address),'value':value,'unit':'bit' if c['function']<3 else 'registro'} for address,value in words.items()]
  if driver.get('protocol','').startswith('SunSpec'):
   start=min(words) if words else None
   if start is not None and [words.get(start),words.get(start+1)]!=[0x5375,0x6E53]:errors.append('Firma SunSpec assente alla base selezionata: verificare la mappa del dispositivo');error_details.append({'message':errors[-1]})
  emit('result',unit=unit,values=decoded,error='; '.join(errors),error_details=error_details,registers=[{'address':a,'value':v} for a,v in words.items()])

if __name__=='__main__':
 try:run(json.loads(sys.stdin.readline()))
 except Exception as error:emit('error',message=str(error));sys.exit(1)

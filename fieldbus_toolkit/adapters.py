"""One read-only USB identity provider, shared by UI and serial workers."""
import hashlib,json,os,pathlib

def ports():
 try:
  from serial.tools import list_ports
  items=list_ports.comports()
 except (ImportError,AttributeError,OSError):
  if os.name!='nt':raise
  # Registry fallback is informative only: it cannot prove USB identity.
  import winreg
  found=[]
  try:
   with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE,r'HARDWARE\DEVICEMAP\SERIALCOMM') as key:
    index=0
    while True:
     try:_,name,_=winreg.EnumValue(key,index)
     except OSError:break
     index+=1;found.append({'device':name,'description':'Porta seriale (identità USB non disponibile)','serial':'','vid':None,'pid':None,'manufacturer':'','fingerprint':'','token':'','reliable':False})
  except OSError:pass
  return found
 result=[]
 for p in items:
  if p.vid is None and not p.device.startswith(('/dev/ttyUSB','/dev/ttyACM','/dev/cu.usb')):continue
  description=p.description or '';manufacturer=p.manufacturer or ''
  if any(word in (description+' '+manufacturer).lower() for word in ('modem','quectel','fibocom','sierra wireless','nmea','qualcomm')):continue
  driver=pathlib.Path('/sys/class/tty')/pathlib.Path(p.device).name/'device/driver'
  if driver.exists() and driver.resolve().name in ('option','option1','qcserial','sierra','sierra_net','usb_wwan'):continue
  device=p.device
  if os.name!='nt':
   aliases=sorted(x for x in pathlib.Path('/dev/serial/by-id').glob('*') if x.resolve()==pathlib.Path(device).resolve())
   if len(aliases)==1:device=str(aliases[0])
  serial=p.serial_number or '';interface=getattr(p,'interface',None) or '';location=getattr(p,'location',None) or p.device
  fingerprint=hashlib.sha256(json.dumps([p.vid,p.pid,serial,interface,'' if serial else location],sort_keys=True).encode()).hexdigest()
  instance=[getattr(p,'hwid',''),device]
  if os.name!='nt':
   try:
    st=pathlib.Path(p.device).stat();instance.extend([st.st_ino,st.st_rdev,st.st_ctime_ns])
   except OSError:continue
  else:
   import winreg
   try:
    with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE,r'HARDWARE\DEVICEMAP\SERIALCOMM') as key:instance.append(winreg.QueryInfoKey(key)[2])
   except OSError:pass
  token=hashlib.sha256(json.dumps([fingerprint,instance],sort_keys=True).encode()).hexdigest()
  result.append({'device':device,'description':description,'serial':serial,'vid':p.vid,'pid':p.pid,'manufacturer':manufacturer,'fingerprint':fingerprint,'token':token,'reliable':bool(serial and interface)})
 return result

def verify(config,required=False):
 if config.get('transport')=='tcp':return
 token=config.get('adapter_token','')
 if not token:
  if required:raise ValueError('Selezionare nuovamente un adattatore USB identificato')
  return
 match=next((p for p in ports() if p['device']==config['device']),None)
 if not match or not match['token'] or match['token']!=token:raise ValueError('Adattatore rimosso o cambiato: aggiornare e selezionare la porta')

"""One validated configuration model for UI, profiles and workers."""
import ipaddress,json,pathlib,re
from fieldbus_core.modbus import parse_unit_ids,coalesce_register_blocks
from fieldbus_core.legacy import parse_refusol_addresses
ROOT=pathlib.Path(__file__).resolve().parent

def catalog():
 result=[{'name':'modbus-generic','firm':'Generico','model':'Registri / bit','protocol':'Modbus','kind':'modbus','modbus':{'function':3,'registers':'0:10'}}]
 for item in json.loads((ROOT/'catalog.json').read_text(encoding='utf-8'))['drivers']:
  if (item.get('kind')=='modbus' and item.get('executable') and item.get('modbus')) or item.get('legacy',{}).get('protocol') in ('aurora','refusol','smanet','smadata'):result.append(item)
 return result

def normalize(data,require_device=True):
 if not isinstance(data,dict):raise ValueError('Configurazione non valida')
 drivers={x['name']:x for x in catalog()};name=str(data.get('driver','aurora-proprietary'))
 if name not in drivers:raise ValueError('Driver non disponibile')
 c={'driver':name,'transport':str(data.get('transport','rtu')),'device':str(data.get('device','')),'host':str(data.get('host',''))}
 for key,default,low,high in [('baudrate',19200,300,115200),('bits',8,7,8),('stopbits',1,1,2),('timeout_ms',1000,100,10000),('budget_s',60,1,180),('retries',0,0,10),('retry_delay_ms',200,0,5000),('expected',1,1,128),('port',502,1,65535),('function',3,1,4)]:
  value=data.get(key,default)
  if isinstance(value,bool) or not re.fullmatch(r'\d+',str(value)):raise ValueError('Valore numerico non valido: '+key)
  c[key]=int(value)
  if not low<=c[key]<=high:raise ValueError('Valore fuori intervallo: '+key)
 c['parity']=str(data.get('parity','N')).upper()
 if c['parity'] not in ('N','E','O'):raise ValueError('Parità non valida')
 if c['transport'] not in ('rtu','ascii','tcp'):raise ValueError('Trasporto non valido')
 legacy=drivers[name].get('legacy',{}).get('protocol')
 parser=parse_refusol_addresses if legacy=='refusol' else parse_unit_ids
 c['units']=','.join(map(str,parser(data.get('units','1'))))
 c['registers']=str(data.get('registers',drivers[name].get('modbus',{}).get('registers','0:1'))).strip()
 if len(c['registers'])>8192:raise ValueError('Mappa troppo estesa')
 blocks=coalesce_register_blocks(c['registers'])
 if not blocks or len(blocks)>256:raise ValueError('Mappa registri non valida o troppo estesa')
 for b in blocks:
  # The shared parser validates quantities, but the complete address must fit.
  address=b.get('address',b.get('first_reg',0));count=b.get('count',b.get('reg_count',1))
  if address<0 or address+count>65536:raise ValueError('Indirizzo registro fuori intervallo')
 if len(c['units'].split(','))*sum(b['count'] for b in blocks)>100000:raise ValueError('Test troppo esteso: ridurre indirizzi o registri')
 for key in ('adapter_token','adapter_fingerprint'):
  c[key]=str(data.get(key,''))
  if c[key] and not re.fullmatch(r'[0-9a-f]{64}',c[key]):raise ValueError('Identità adattatore non valida')
 c['rts']=str(data.get('rts','auto'));c['dtr']=str(data.get('dtr','auto'))
 if c['rts'] not in ('auto','on','off') or c['dtr'] not in ('auto','on','off'):raise ValueError('RTS/DTR non validi')
 legacy=drivers[name].get('legacy',{}).get('protocol')
 if legacy in ('smanet','smadata') and (c['rts']!='auto' or c['dtr']!='auto'):raise ValueError('SMA gestisce RTS/DTR tramite YASDI: selezionare Predefinito')
 if legacy:
  if c['transport']!='rtu':raise ValueError('Il driver proprietario richiede la porta seriale')
  if (c['bits'],c['parity'],c['stopbits'])!=(8,'E' if legacy=='refusol' else 'N',1):raise ValueError('Il driver richiede '+('8E1' if legacy=='refusol' else '8N1'))
 if c['transport']=='tcp':
  try:address=ipaddress.ip_address(c['host'])
  except ValueError:raise ValueError('Inserire un indirizzo IP esplicito, senza URL') from None
  if address.is_multicast or address.is_unspecified:raise ValueError('Destinazione TCP non valida')
 else:
  if (require_device and not c['device']) or len(c['device'])>256 or any(ord(x)<32 for x in c['device']):raise ValueError('Selezionare una porta seriale')
 return c

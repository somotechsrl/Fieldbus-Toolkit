"""Typed SQLite profiles; no serialized application documents in the database."""
import os,pathlib,sqlite3
from contextlib import contextmanager
from .config import normalize,catalog

class Store:
 def __init__(self,path=None):
  if path is None:
   base=pathlib.Path(os.environ.get('LOCALAPPDATA',pathlib.Path.home()/'.local/share'))/'Fieldbus-Toolkit';base.mkdir(parents=True,exist_ok=True,mode=0o700);path=base/'profiles.sqlite3'
  self.path=str(path)
  with self.connection() as db:
   db.executescript('''
    CREATE TABLE IF NOT EXISTS drivers(id INTEGER PRIMARY KEY AUTOINCREMENT,name TEXT NOT NULL UNIQUE,firm TEXT NOT NULL,model TEXT NOT NULL,protocol TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS profiles(id INTEGER PRIMARY KEY AUTOINCREMENT,name TEXT NOT NULL UNIQUE,
    driver_id INTEGER NOT NULL REFERENCES drivers(id),transport TEXT NOT NULL CHECK(transport IN ('rtu','ascii','tcp')),device TEXT NOT NULL,host TEXT NOT NULL,
    baudrate INTEGER NOT NULL,bits INTEGER NOT NULL,parity TEXT NOT NULL,stopbits INTEGER NOT NULL,timeout_ms INTEGER NOT NULL,
    budget_s INTEGER NOT NULL,retries INTEGER NOT NULL,retry_delay_ms INTEGER NOT NULL,expected INTEGER NOT NULL,port INTEGER NOT NULL,
    function INTEGER NOT NULL,rts TEXT NOT NULL,dtr TEXT NOT NULL,adapter_fingerprint TEXT NOT NULL DEFAULT '');
    CREATE TABLE IF NOT EXISTS profile_units(id INTEGER PRIMARY KEY AUTOINCREMENT,profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    ordinal INTEGER NOT NULL,unit INTEGER NOT NULL CHECK(unit BETWEEN 0 AND 247),UNIQUE(profile_id,ordinal),UNIQUE(profile_id,unit));
    CREATE TABLE IF NOT EXISTS profile_blocks(id INTEGER PRIMARY KEY AUTOINCREMENT,profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    ordinal INTEGER NOT NULL,address INTEGER NOT NULL CHECK(address BETWEEN 0 AND 65535),quantity INTEGER NOT NULL CHECK(quantity BETWEEN 1 AND 125),UNIQUE(profile_id,ordinal));
    PRAGMA user_version=1;
   ''')
   db.executemany('INSERT OR IGNORE INTO drivers(name,firm,model,protocol) VALUES(?,?,?,?)',[(d['name'],d.get('firm',''),d.get('model',''),d.get('protocol','')) for d in catalog()])
 @contextmanager
 def connection(self):
  db=sqlite3.connect(self.path);db.row_factory=sqlite3.Row;db.execute('PRAGMA foreign_keys=ON')
  try:
   with db:yield db
  finally:db.close()
 def list(self):
  with self.connection() as db:return [dict(r) for r in db.execute('SELECT p.id,p.name,d.name AS driver FROM profiles p JOIN drivers d ON d.id=p.driver_id ORDER BY p.name')]
 def get(self,id):
  with self.connection() as db:
   row=db.execute('SELECT p.*,d.name AS driver FROM profiles p JOIN drivers d ON d.id=p.driver_id WHERE p.id=?',(int(id),)).fetchone()
   if row is None:raise ValueError('Profilo non trovato')
   result=dict(row);result.pop('driver_id');result['units']=','.join(str(r[0]) for r in db.execute('SELECT unit FROM profile_units WHERE profile_id=? ORDER BY ordinal',(id,)))
   result['registers']=' '.join(f'{r[0]}:{r[1]}' for r in db.execute('SELECT address,quantity FROM profile_blocks WHERE profile_id=? ORDER BY ordinal',(id,)))
   return result
 def save(self,name,config):
  c=normalize(config,require_device=False);name=str(name).strip()
  if not name or len(name)>80 or any(ord(x)<32 for x in name):raise ValueError('Nome profilo non valido')
  driver=c.pop('driver');c.pop('adapter_token',None)
  units=list(map(int,c.pop('units').split(',')));registers=c.pop('registers');blocks=[]
  for token in registers.split():
   parts=token.split(':');address=int(parts[0]);quantity=int(parts[1]) if len(parts)>1 else 1
   while quantity:count=min(quantity,125);blocks.append((address,count));address+=count;quantity-=count
  with self.connection() as db:
   c['driver_id']=db.execute('SELECT id FROM drivers WHERE name=?',(driver,)).fetchone()[0]
   old=db.execute('SELECT id FROM profiles WHERE name=?',(name,)).fetchone()
   if old:
    id=old[0];db.execute('UPDATE profiles SET '+','.join(k+'=?' for k in c)+' WHERE id=?',[*c.values(),id]);db.execute('DELETE FROM profile_units WHERE profile_id=?',(id,));db.execute('DELETE FROM profile_blocks WHERE profile_id=?',(id,))
   else:id=db.execute('INSERT INTO profiles(name,'+','.join(c)+') VALUES('+','.join('?' for _ in range(len(c)+1))+')',[name,*c.values()]).lastrowid
   db.executemany('INSERT INTO profile_units(profile_id,ordinal,unit) VALUES(?,?,?)',[(id,i,u) for i,u in enumerate(units)])
   db.executemany('INSERT INTO profile_blocks(profile_id,ordinal,address,quantity) VALUES(?,?,?,?)',[(id,i,a,q) for i,(a,q) in enumerate(blocks)])
   return id
 def delete(self,id):
  with self.connection() as db:db.execute('DELETE FROM profiles WHERE id=?',(int(id),))

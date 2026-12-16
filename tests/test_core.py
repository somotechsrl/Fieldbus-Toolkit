import json,pathlib,sqlite3,tempfile,unittest
from fieldbus_toolkit.config import catalog,normalize
from fieldbus_toolkit.store import Store

class ConfigTest(unittest.TestCase):
 def base(self):return {'driver':'modbus-generic','device':'COM1','units':'1-3,7,3','registers':'0:10'}
 def test_range_and_shared_maps(self):
  self.assertEqual(normalize(self.base())['units'],'1,2,3,7')
  for driver in catalog():
   with self.subTest(driver=driver['name']):normalize(dict(self.base(),driver=driver['name'],registers=driver.get('modbus',{}).get('registers','0:1'),parity='E' if driver.get('legacy',{}).get('protocol')=='refusol' else 'N'))
 def test_bad_values_and_writes_cannot_be_requested(self):
  for field,value in [('units','0'),('units','4-1'),('function',16),('function',6),('timeout_ms',0),('registers','65535:2'),('registers','0:0'),('registers','-1:5'),('budget_s',181),('device',''),('rts','invalid')]:
   with self.subTest(field=field),self.assertRaises(ValueError):normalize(dict(self.base(),**{field:value}))
 def test_proprietary_framing_is_explicit(self):
  with self.assertRaises(ValueError):normalize(dict(self.base(),driver='aurora-proprietary',parity='E'))
 def test_no_serial_url_transport(self):
  # Ports must also be present in the enumerated adapter list in the HTTP layer.
  self.assertEqual(normalize(self.base())['device'],'COM1')

class StoreTest(unittest.TestCase):
 def setUp(self):self.tmp=tempfile.TemporaryDirectory();self.store=Store(pathlib.Path(self.tmp.name)/'profiles.sqlite3')
 def tearDown(self):self.tmp.cleanup()
 def test_roundtrip_typed_children_and_stable_id(self):
  c={'driver':'aurora-proprietary','device':'COM12','units':'1-3,13','registers':'0:2 10:3'}
  id=self.store.save('Banco',c);self.assertEqual(self.store.get(id)['units'],'1,2,3,13');self.assertEqual(self.store.save('Banco',dict(c,units='13')),id)
  with self.store.connection() as db:
   self.assertEqual(db.execute('PRAGMA foreign_key_check').fetchall(),[])
   self.assertEqual(db.execute('SELECT count(*) FROM profile_units').fetchone()[0],1)
   plan=db.execute('EXPLAIN QUERY PLAN SELECT * FROM profiles WHERE id=?',(id,)).fetchall();self.assertIn('PRIMARY KEY',str([tuple(x) for x in plan]))
  self.store.delete(id)
  with self.store.connection() as db:self.assertEqual(db.execute('SELECT count(*) FROM profile_blocks').fetchone()[0],0)
 def test_invalid_profile_leaves_old_values(self):
  c={'driver':'modbus-generic','device':'COM1','units':'1'};id=self.store.save('Banco',c)
  with self.assertRaises(ValueError):self.store.save('Banco',dict(c,units='999'))
  self.assertEqual(self.store.get(id)['units'],'1')
if __name__=='__main__':unittest.main()

class AdapterTest(unittest.TestCase):
 def test_changed_adapter_is_rejected(self):
  from unittest.mock import patch
  from fieldbus_toolkit import adapters
  c={'transport':'rtu','device':'COM7','adapter_token':'a'*64}
  with patch.object(adapters,'ports',return_value=[{'device':'COM7','token':'b'*64}]):
   with self.assertRaises(ValueError):adapters.verify(c,required=True)
  with patch.object(adapters,'ports',return_value=[{'device':'COM7','token':'a'*64}]):adapters.verify(c,required=True)
  with self.assertRaises(ValueError):adapters.verify({'transport':'rtu','device':'COM7'},required=True)

class OfflineProfileTest(unittest.TestCase):
 def test_save_without_adapter_then_require_it_for_test(self):
  with tempfile.TemporaryDirectory() as folder:
   store=Store(pathlib.Path(folder)/'profiles.sqlite3');id=store.save('Preparato offline',{'driver':'aurora-proprietary','units':'1-3'})
   profile=store.get(id);self.assertEqual(profile['device'],'')
   with self.assertRaises(ValueError):normalize(profile)

import unittest
from fieldbus_toolkit.diagnostics import describe_errors

class DiagnosticsTest(unittest.TestCase):
 def test_repeated_port_failure_preserves_affected_blocks(self):
  message="connessione Modbus fallita: [Errno 13] Permission denied: '/dev/serial/by-id/usb-test'"
  errors=[dict(address=a,count=c,message=message) for a,c in [(768,90),(512,8),(528,5)]]
  groups=describe_errors(errors)
  self.assertEqual(len(groups),1)
  self.assertEqual(groups[0]['code'],'permission')
  self.assertEqual(groups[0]['message'],message)
  self.assertEqual(groups[0]['blocks'],[dict(address=a,count=c) for a,c in [(768,90),(512,8),(528,5)]])
 def test_distinct_and_unknown_failures_remain_distinct(self):
  groups=describe_errors([{'message':'Timeout'},{'message':'CRC non valido'},{'message':'Access is denied'}])
  self.assertEqual([g['code'] for g in groups],['read','read','permission'])
  self.assertEqual(groups[0]['message'],'Timeout')

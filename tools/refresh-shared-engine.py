#!/usr/bin/env python3
"""Build a reusable engine wheel; the delivered application needs no source checkout."""
import argparse,hashlib,json,pathlib,subprocess,sys,zipfile
p=argparse.ArgumentParser();p.add_argument('source',type=pathlib.Path);a=p.parse_args();root=pathlib.Path(__file__).resolve().parents[1]
version='0.1.0';records={}
with zipfile.ZipFile(root/'vendor'/f'fieldbus_core-{version}-py3-none-any.whl','w',zipfile.ZIP_DEFLATED) as z:
 for name in ('modbus.py','legacy.py'):
  data=(a.source/'targets/linux/src/nowireos_linux'/name).read_bytes();records[name]=hashlib.sha256(data).hexdigest();z.writestr('fieldbus_core/'+name,data)
 z.writestr('fieldbus_core/__init__.py','')
 info='fieldbus_core-'+version+'.dist-info/'
 z.writestr(info+'METADATA','Metadata-Version: 2.1\nName: fieldbus-core\nVersion: '+version+'\nRequires-Dist: pyserial==3.5\nRequires-Dist: pymodbus==3.11.1\n')
 z.writestr(info+'WHEEL','Wheel-Version: 1.0\nGenerator: shared-protocol-export\nRoot-Is-Purelib: true\nTag: py3-none-any\n')
 z.writestr(info+'RECORD','')
(root/'vendor/provenance.json').write_text(json.dumps({'source_project':'NoWireOS-U','commit':subprocess.check_output(['git','-C',str(a.source),'rev-parse','HEAD'],text=True).strip(),'sha256':records,'note':'Shared low-level readers only; no NoWireOS runtime/service/configuration dependency.'},indent=2)+'\n')
(root/'fieldbus_toolkit/catalog.json').write_bytes((a.source/'targets/linux/src/nowireos_linux/driver_catalog.json').read_bytes())
(root/'vendor/yasdi-src.zip').write_bytes((a.source/'targets/teltonika/native/dist/yasdi-1.8.1build9-src.zip').read_bytes())
(root/'vendor/yasdi_reader.c').write_bytes((a.source/'targets/linux/deploy/yasdi_reader.c').read_bytes())

subprocess.run([sys.executable, str(root/'tools/export-rust-tables.py')], check=True)

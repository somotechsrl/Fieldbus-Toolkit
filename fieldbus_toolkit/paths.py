import os,pathlib

def native_dir():
 bundled=pathlib.Path(__file__).resolve().parent/'native'
 if bundled.is_dir():return bundled
 development=pathlib.Path(__file__).resolve().parents[1]/'build/native'/('windows' if os.name=='nt' else 'linux')
 return development if development.is_dir() else bundled

def sma_helper():
 helper=native_dir()/('nowireos-yasdi.exe' if os.name=='nt' else 'nowireos-yasdi')
 if not helper.is_file():raise RuntimeError('Componente SMA mancante: estrarre o reinstallare il pacchetto completo del toolkit')
 return helper

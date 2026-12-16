"""Package the complete Windows runtime using wixl, inside the MSI container."""
import hashlib
import pathlib
import subprocess
import uuid
import xml.etree.ElementTree as ET
from release_version import read_version

ROOT = pathlib.Path(__file__).resolve().parents[1]
PAYLOAD = ROOT / 'build/rust-windows/Fieldbus-Toolkit'
VERSION = read_version()
NAMESPACE = uuid.UUID('4a54d416-f332-4e2c-86e4-675e355435f5')
NS = 'http://schemas.microsoft.com/wix/2006/wi'
ET.register_namespace('', NS)

def element(parent, tag, **attributes):
    return ET.SubElement(parent, '{' + NS + '}' + tag, attributes)

def identifier(prefix, path):
    return prefix + hashlib.sha256(str(path).encode()).hexdigest()[:24]

wix = ET.Element('{' + NS + '}Wix')
product = element(wix, 'Product', Id=str(uuid.uuid5(NAMESPACE, VERSION)),
                  Name='Fieldbus Toolkit', Language='1040', Version=VERSION,
                  Manufacturer='Somotech', UpgradeCode=str(NAMESPACE))
element(product, 'Package', InstallerVersion='500', Compressed='yes',
        InstallScope='perMachine', Description='Fieldbus Toolkit — diagnostica locale')
element(product, 'Media', Id='1', Cabinet='fieldbus.cab', EmbedCab='yes')
element(product, 'Property', Id='ARPCOMMENTS', Value='Diagnostica locale in sola lettura USB/RS485 e Modbus TCP.')
element(product, 'Property', Id='ARPNOMODIFY', Value='1')
element(product, 'Property', Id='REINSTALLMODE', Value='amus')
element(product, 'Icon', Id='FieldbusToolkit.ico', SourceFile='../packaging/icon/fieldbus-toolkit.ico')
element(product, 'Property', Id='ARPPRODUCTICON', Value='FieldbusToolkit.ico')
helper = ROOT / 'build/msi-folders.dll'
subprocess.run(['x86_64-w64-mingw32-gcc', '-shared', '-Os',
                str(ROOT / 'packaging/msi-folders.c'), '-o', str(helper),
                '-lmsi', '-lshell32'], check=True)
element(product, 'Binary', Id='FolderHelper', SourceFile='msi-folders.dll')
element(product, 'CustomAction', Id='ResolvePublicDesktop', BinaryKey='FolderHelper',
        DllEntry='ResolvePublicDesktop', Return='check', Execute='immediate')
upgrade = element(product, 'Upgrade', Id=str(NAMESPACE))
element(upgrade, 'UpgradeVersion', Minimum='0.0.0', IncludeMinimum='yes',
        Maximum=VERSION, IncludeMaximum='no', Property='PREVIOUSVERSIONSINSTALLED')
element(upgrade, 'UpgradeVersion', Minimum=VERSION, IncludeMinimum='no',
        OnlyDetect='yes', Property='NEWERVERSIONDETECTED')
element(product, 'Condition', Message='È già installata una versione più recente di Fieldbus Toolkit.').text = 'NOT NEWERVERSIONDETECTED'
sequence = element(product, 'InstallExecuteSequence')
element(sequence, 'RemoveExistingProducts', After='InstallInitialize')
element(sequence, 'Custom', Action='ResolvePublicDesktop', Before='CostInitialize')
ui_sequence = element(product, 'InstallUISequence')
element(ui_sequence, 'Custom', Action='ResolvePublicDesktop', Before='CostInitialize')
target = element(product, 'Directory', Id='TARGETDIR', Name='SourceDir')
programs = element(target, 'Directory', Id='ProgramFiles64Folder')
install = element(programs, 'Directory', Id='INSTALLDIR', Name='Fieldbus Toolkit')
directories = {pathlib.Path('.'): install}
feature = element(product, 'Feature', Id='Complete', Title='Fieldbus Toolkit', Level='1')
files = sorted(p for p in PAYLOAD.rglob('*') if p.is_file() and '__pycache__' not in p.parts and p.suffix != '.pyc')
if not files or not (PAYLOAD / 'Fieldbus-Toolkit.exe').is_file():
    raise SystemExit('Build Windows mancante')
payload_version = (PAYLOAD.parent / 'version.txt').read_text().strip()
if payload_version != VERSION:
    raise SystemExit('Versione build Windows diversa: ricostruire il pacchetto Windows prima dell’MSI')
for path in files:
    relative = path.relative_to(PAYLOAD)
    parent = pathlib.Path('.')
    for part in relative.parent.parts:
        child = parent / part
        if child not in directories:
            directories[child] = element(directories[parent], 'Directory', Id=identifier('D', child), Name=part)
        parent = child
    component_id = identifier('C', relative)
    component = element(directories[parent], 'Component', Id=component_id,
                        Guid=str(uuid.uuid5(NAMESPACE, str(relative))), Win64='yes')
    element(component, 'File', Id=identifier('F', relative), Source=str(path.relative_to(ROOT / 'build')), Name=path.name, KeyPath='yes', DiskId='1')
    element(feature, 'ComponentRef', Id=component_id)
menu = element(target, 'Directory', Id='ProgramMenuFolder')
menu = element(menu, 'Directory', Id='ApplicationProgramsFolder', Name='Fieldbus Toolkit')
desktop = element(target, 'Directory', Id='PUBLICDESKTOP', Name='Desktop')
for directory, component_id, guid_name, shortcut_id, remove_folder in (
        (menu, 'StartMenuShortcut', 'start-menu', 'LaunchToolkit', True),
        (desktop, 'DesktopShortcut', 'public-desktop', 'LaunchToolkitDesktop', False)):
    shortcut = element(directory, 'Component', Id=component_id,
                       Guid=str(uuid.uuid5(NAMESPACE, guid_name)), Win64='yes')
    element(shortcut, 'Shortcut', Id=shortcut_id, Name='Fieldbus Toolkit',
            Target='[INSTALLDIR]Fieldbus-Toolkit.exe', WorkingDirectory='INSTALLDIR',
            Description='Diagnostica USB/RS485 e Modbus TCP', Icon='FieldbusToolkit.ico')
    if remove_folder:
        element(shortcut, 'RemoveFolder', Id='RemoveStartMenuFolder', On='uninstall')
    element(shortcut, 'RegistryValue', Root='HKLM', Key=r'Software\Somotech\FieldbusToolkit',
            Name=component_id, Type='integer', Value='1', KeyPath='yes')
    element(feature, 'ComponentRef', Id=component_id)
source = ROOT / 'build/fieldbus-toolkit.wxs'
ET.indent(wix)
ET.ElementTree(wix).write(source, encoding='utf-8', xml_declaration=True)
output = ROOT / 'dist' / f'fieldbus-toolkit_{VERSION}_windows-x64.msi'
subprocess.run(['wixl', '-v', '-a', 'x64', '-o', str(output), str(source)], cwd=ROOT / 'build', check=True)
from msi_ui import add_ui
add_ui(output, ROOT / 'build/msi-ui')
print(f'MSI creato con {len(files)} file: {output}')

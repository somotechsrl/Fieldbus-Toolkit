import json,os,pathlib,re,subprocess,sys,time
from playwright.sync_api import sync_playwright,expect
ROOT=pathlib.Path(__file__).resolve().parents[1]
command=[os.environ['TOOLKIT_BINARY']]
# Maps repository unreachable on purpose: the check must fail cleanly, without network access.
process=subprocess.Popen(command+['--no-browser'],cwd=ROOT,stdout=subprocess.PIPE,text=True,env={**os.environ,'FIELDBUS_MAPS_REPOSITORY':'http://127.0.0.1:9','FIELDBUS_MAPS_KEY':'github_pat_browser_check_0000000000'})
try:
 line=process.stdout.readline().strip();assert line.startswith('READY '),line
 url=line[6:];base,token=url.split('/#');base+='/'
 with sync_playwright() as p:
  browser=p.chromium.launch(headless=True,args=['--no-sandbox'])
  for width,height in [(1440,1000),(390,844)]:
   context=browser.new_context(viewport={'width':width,'height':height});page=context.new_page();errors=[];page.on('pageerror',lambda error:errors.append(str(error)))
   page.goto(url);expect(page.locator('#driver')).to_have_value('aurora-proprietary');page.wait_for_timeout(300)
   page.reload();expect(page.locator('#driver')).to_have_value('aurora-proprietary');assert page.locator('#driver option').count()>=60
   logo=page.locator('header .site-logo');expect(logo).to_be_visible();assert logo.evaluate('(e)=>e.complete&&e.naturalWidth>0')
   logo_box=logo.bounding_box();title_box=page.locator('header h1').bounding_box();header_box=page.locator('header').bounding_box()
   assert logo_box['x']<=title_box['x'] and logo_box['y']<=title_box['y']+title_box['height'] and abs(logo_box['x']-page.locator('#configCard').bounding_box()['x'])<=1,(logo_box,title_box)
   assert logo_box['width']>=130 and logo_box['height']<=title_box['height']+20
   firms=page.locator('#firm option').evaluate_all('(options)=>options.map(o=>o.value).filter(Boolean)')
   assert len(firms)==len(set(firms)) and len(firms)>1
   for firm in firms:
    page.locator('#firm').select_option(firm)
    assert page.locator('#driver option').count()>0
    assert page.evaluate("drivers.filter(d=>d.firm===$('firm').value).map(d=>d.name)")==page.locator('#driver option').evaluate_all('(options)=>options.map(o=>o.value)')
   page.locator('#firm').select_option('')
   page.locator('#driver').select_option('aurora-proprietary');page.locator('#baudrate').select_option('38400')
   aurora_firm=page.evaluate("drivers.find(d=>d.name==='aurora-proprietary').firm")
   page.locator('#firm').select_option(aurora_firm)
   expect(page.locator('#driver')).to_have_value('aurora-proprietary');expect(page.locator('#baudrate')).to_have_value('38400')
   page.locator('#firm').select_option('');expect(page.locator('#baudrate')).to_have_value('38400')
   config_box=page.locator('#configCard').bounding_box();result_box=page.locator('#resultsCard').bounding_box()
   if width>1000:
    assert config_box['height']==result_box['height'] and config_box['y']==result_box['y'] and config_box['x']+config_box['width']<result_box['x']
   else:
    assert result_box['y']>=config_box['y']+config_box['height']
   assert page.locator('#traceCard').count()==0 and not page.locator('#trace').is_visible()
   expect(page.locator('#legend > span').first).to_be_visible()  # first poll rendered
   before_trace=page.locator('#resultsCard').evaluate('(e)=>{const r=e.getBoundingClientRect();return [r.width,r.height,r.left,r.top+scrollY]}');page.locator('#showTrace').click();expect(page.locator('#traceDialog')).to_be_visible();trace_dialog=page.locator('#traceDialog').bounding_box()
   assert trace_dialog['width']<=width and trace_dialog['x']>=0 and page.locator('#trace').bounding_box()['height']>=200
   page.screenshot(path=str(ROOT/'build'/f'trace-{width}.png'))
   page.locator('#closeTrace').click();expect(page.locator('#traceDialog')).not_to_be_visible();assert page.locator('#resultsCard').evaluate('(e)=>{const r=e.getBoundingClientRect();return [r.width,r.height,r.left,r.top+scrollY]}')==before_trace
   expect(page.locator('#mapsInfo')).to_have_text(re.compile(r'^Mappe: Incorporate · \d+$'));maps_button=page.locator('#updateMaps').evaluate('(e)=>{const r=e.getBoundingClientRect();return [r.width,r.height,r.left,r.top+scrollY]}');config_info=page.locator('#configCard .section-title .info').first.bounding_box()
   assert abs(config_info['width']-config_info['height'])<0.5,config_info
   page.locator('#updateMaps').click();expect(page.locator('#mapsDialog')).to_be_visible();expect(page.locator('#mapsVersions tr')).to_have_count(5);expect(page.locator('#mapsKeyState')).to_have_text('Configurata (variabile)');expect(page.locator('#mapsRemoveKey')).to_be_disabled();expect(page.locator('#mapsChanges')).to_contain_text('Verifica su GitHub');expect(page.locator('#mapsLegend > span')).to_have_count(3)
   dialog_box=page.locator('#mapsDialog').bounding_box();info=page.locator('#mapsDialog .info').bounding_box();assert abs(info['width']-info['height'])<0.5,info;assert dialog_box['width']<=width,dialog_box
   status_box=page.locator('#status').bounding_box();page.locator('#mapsCheck').click();expect(page.locator('#status')).to_have_class(re.compile('error'));expect(page.locator('#status')).to_contain_text('GitHub non raggiungibile');assert page.locator('#mapsDialog').bounding_box()==dialog_box and page.locator('#status').bounding_box()==status_box
   page.locator('#mapsKey').fill('chiave errata');page.locator('#mapsSaveKey').click();expect(page.locator('#status')).to_have_text('Chiave di accesso non valida');assert page.locator('#mapsDialog').bounding_box()==dialog_box
   heights={page.locator(f'#{name}').bounding_box()['height'] for name in ['mapsKey','mapsSaveKey','mapsRemoveKey','mapsCheck','mapsImport','mapsEmbedded']};assert len(heights)==1,heights
   assert page.locator('#mapsDialog').evaluate('(e)=>e.scrollWidth<=e.clientWidth'),'no horizontal scroll in the maps dialog'
   page.screenshot(path=str(ROOT/'build'/f'maps-{width}.png'))
   page.locator('#closeMaps').click();expect(page.locator('#mapsDialog')).not_to_be_visible();assert page.locator('#updateMaps').evaluate('(e)=>{const r=e.getBoundingClientRect();return [r.width,r.height,r.left,r.top+scrollY]}')==maps_button
   assert page.evaluate('document.documentElement.scrollWidth')<=width
   before=page.locator('#status').bounding_box();results=page.locator('#results').bounding_box()
   page.evaluate("status('Errore di test molto lungo: '.repeat(200),'error')")
   assert page.locator('#status').bounding_box()==before
   assert page.locator('#results').bounding_box()==results
   assert page.locator('#status').evaluate('(e)=>e.scrollHeight>e.clientHeight')
   page.locator('.info').first.click();box=page.locator('.info').first.bounding_box();assert box['width']==box['height']==22;expect(page.locator('#help')).to_be_visible();page.locator('#closeHelp').click()
   page.locator('#driver').select_option('modbus-generic');page.locator('#transport').select_option('tcp');page.locator('#host').fill('127.0.0.1');page.locator('#units').fill('1-5,6,7,8');page.locator('#profileName').fill('Banco '+str(width));page.locator('#save').click();expect(page.locator('#status')).to_have_text('Profilo salvato');page.wait_for_timeout(700);expect(page.locator('#status')).to_have_text('Profilo salvato')
   saved_profile=page.locator('#profiles').input_value()
   page.locator('#firm').select_option(aurora_firm)
   page.locator('#profiles').select_option('');page.locator('#profiles').select_option(saved_profile)
   expect(page.locator('#driver')).to_have_value('modbus-generic');expect(page.locator('#firm')).to_have_value('Generico')
   expect(page.locator('#transport')).to_have_value('tcp');expect(page.locator('#units')).to_have_value('1,2,3,4,5,6,7,8')
   assert page.evaluate('document.documentElement.scrollWidth')<=width
   page.screenshot(path=str(ROOT/'build'/f'ui-{width}.png'),full_page=True)
   page.evaluate("records=[{unit:1,values:Array.from({length:45},(_,i)=>({field:'Registro '+i,value:i,unit:'V'})),error:'Dettaglio errore esteso '.repeat(200)}];render()")
   expect(page.locator('#results tr')).to_have_count(20);page.locator('#next').click();expect(page.locator('#page')).to_have_text('Pagina 2 di 3')
   button=page.locator('#results .info').first;box=button.bounding_box();assert box['width']==box['height']==22;button.click();expect(page.locator('#help')).to_be_visible();page.locator('#closeHelp').click()
   assert page.locator('#results tr').first.bounding_box()['height']<=40
   message="Connessione Modbus fallita: [Errno 13] Permission denied: '/dev/serial/by-id/usb-FTDI_FT4232H_Device_TEST-if03-port0'"
   diagnostic={'code':'permission','title':'Accesso alla porta negato','hint':'Verifica i permessi sulla porta seriale e il gruppo dialout.','message':message,'blocks':[{'address':768,'count':90},{'address':512,'count':8},{'address':528,'count':5}]}
   original='; '.join(f"Registro {b['address']}, quantità {b['count']}: {message}" for b in diagnostic['blocks'])
   page.evaluate("data=>{testConfig={driver:'modbus-generic',transport:'rtu',device:'/dev/serial/by-id/usb-FTDI_FT4232H_Device_TEST-if03-port0'};showDiagnostic(data)}",{'unit':1,'error':original,'diagnostics':[diagnostic]})
   expect(page.locator('#helpTitle')).to_have_text('Dettagli della lettura')
   expect(page.locator('.diagnostic-issue h3')).to_have_text('Accesso alla porta negato')
   expect(page.locator('.diagnostic-blocks li')).to_have_count(3)
   expect(page.locator('.diagnostic-context')).to_contain_text('Unit / Slave')
   expect(page.locator('#help .diagnostic-raw').first).not_to_be_visible()
   assert page.locator('#help').evaluate('(e)=>e.scrollWidth<=e.clientWidth')
   page.screenshot(path=str(ROOT/'build'/f'diagnostic-{width}.png'),full_page=True)
   page.get_by_text('Dettaglio tecnico',exact=True).click()
   expect(page.locator('#help .diagnostic-raw').first).to_have_text(message)
   page.get_by_text('Messaggio originale completo',exact=True).click()
   expect(page.locator('#help .diagnostic-raw').last).to_have_text(original)
   page.locator('#closeHelp').click()
   page.locator('.info').first.focus();page.keyboard.press('Enter')
   expect(page.locator('#helpTitle')).to_have_text('Informazioni')
   expect(page.locator('.diagnostic-context')).to_have_count(0)
   page.keyboard.press('Escape');expect(page.locator('#help')).not_to_be_visible()
   assert not errors,errors
   # Multi-address tests: one summary row per address, details in a popup.
   page.evaluate("""()=>{const ok=u=>({unit:u,values:[{field:'10',value:10,unit:'registro'},{field:'11',value:11.5,unit:'registro'}],error:'',diagnostics:[]});
    testConfig={driver:'modbus-generic',transport:'rtu',device:'/dev/ttyUSB0',units:'1,2,3,4,5'};jobState='timeout';pagers.results.page=0;clearInterval(timer);
    records=[ok(1),{unit:2,values:[],error:'Registro 10, quantità 2: Timeout risposta',diagnostics:[{code:'read',title:'Lettura non riuscita',hint:'Verifica i parametri.',message:'Timeout risposta',blocks:[{address:10,count:2}]}]},
     {...ok(3),error:'Registro 20, quantità 1: Eccezione Modbus 2',diagnostics:[{code:'read',title:'Lettura non riuscita',hint:'Verifica i parametri.',message:'Eccezione Modbus 2',blocks:[{address:20,count:1}]}]},ok(4)];render()}""")
   expect(page.locator('#resultsHead th').first).to_have_text('Indirizzo')
   expect(page.locator('#results tr')).to_have_count(5)
   expect(page.locator('#devices')).to_have_text('5 indirizzi')
   expect(page.locator('#counts')).to_have_text(re.compile(r'2 OK\s*2 errori \(1 parziale\)\s*1 non letto'))
   expect(page.locator('#results tr').nth(1)).to_contain_text('Errore')
   expect(page.locator('#results tr').nth(2)).to_contain_text('Parziale')
   expect(page.locator('#results tr').nth(4)).to_contain_text('Non letto')
   assert page.locator('#results tr').nth(4).locator('.info').count()==0
   colors=page.locator('#results .dot').evaluate_all('(dots)=>dots.map(d=>getComputedStyle(d).backgroundColor)')
   assert colors[:4]==['rgb(22, 142, 129)','rgb(203, 100, 104)','rgb(199, 155, 57)','rgb(22, 142, 129)'],colors
   for row in range(5):assert page.locator('#results tr').nth(row).bounding_box()['height']<=40
   box=page.locator('#results .info').first.bounding_box();assert box['width']==box['height']==22,box
   assert page.evaluate('document.documentElement.scrollWidth')<=width
   page.screenshot(path=str(ROOT/'build'/f'summary-{width}.png'),full_page=True)
   page.locator('#results tr').first.click()
   expect(page.locator('#helpTitle')).to_have_text('Indirizzo 1')
   expect(page.locator('#help .address-values tbody tr')).to_have_count(2)
   expect(page.locator('#help .address-values tbody tr').nth(1)).to_contain_text('11,5')
   expect(page.locator('#help .diagnostic-issue')).to_have_count(0)
   assert page.locator('#help').evaluate('(e)=>e.scrollWidth<=e.clientWidth')
   page.locator('#closeHelp').click()
   page.locator('#results tr').nth(2).locator('.info').focus();page.keyboard.press('Enter')
   expect(page.locator('#helpTitle')).to_have_text('Indirizzo 3')
   expect(page.locator('.address-outcome')).to_contain_text('Parziale')
   expect(page.locator('#help .diagnostic-blocks li')).to_have_text('Registro 20 · quantità 1')
   page.screenshot(path=str(ROOT/'build'/f'summary-popup-{width}.png'))
   page.keyboard.press('Escape');expect(page.locator('#help')).not_to_be_visible()
   page.evaluate("jobState='running';records=records.slice(0,2);render()")
   expect(page.locator('#counts')).to_contain_text('3 in attesa')
   expect(page.locator('#results tr').nth(4)).to_contain_text('In attesa')
   # Per-launch token and Origin checks apply even to local malicious pages.
   denied=context.request.post(base+'api/stop',data={},headers={'X-Toolkit-Token':'wrong'});assert denied.status==403
   denied=context.request.post(base+'api/stop',data={},headers={'X-Toolkit-Token':token,'Origin':'http://evil.example'});assert denied.status==403
   context.close();print('Browser validation passed:',width,flush=True)
  browser.close()
finally:
 process.terminate();process.wait(timeout=5)

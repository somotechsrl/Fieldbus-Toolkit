"""Presentation data for read failures, retaining every original diagnostic."""
def describe_errors(errors):
 groups={}
 for error in errors:
  message=error['message'];lower=message.lower()
  if 'permission denied' in lower or 'errno 13' in lower or 'access is denied' in lower:
   code='permission';title='Accesso alla porta negato';hint='Verifica i permessi effettivi sulla porta seriale. Il pacchetto Linux assegna automaticamente l’accesso agli adattatori USB alla sessione desktop locale attiva tramite udev e systemd-logind. Se l’accesso resta negato, verifica che la regola sia installata e applicata alla porta. Per sessioni SSH o senza desktop controlla anche il gruppo della porta (spesso dialout) e i gruppi effettivi del processo: il solo login nell’applicazione non li aggiorna.'
  else:
   code='read';title='Lettura non riuscita';hint='Verifica i dettagli tecnici e i parametri del collegamento prima di ripetere la prova.'
  key=(code,message)
  if key not in groups:groups[key]={'code':code,'title':title,'hint':hint,'message':message,'blocks':[]}
  if 'address' in error:groups[key]['blocks'].append({'address':error['address'],'count':error['count']})
 return list(groups.values())

import sys,json,subprocess,pathlib,time
sys.stdin.reconfigure(encoding="utf-8")
sys.stdout.reconfigure(encoding="utf-8")
args=sys.argv[1:]
def emit(value):
 print(json.dumps(value,ensure_ascii=False),flush=True)
def option(name,default=None):
 return args[args.index(name)+1] if name in args else default
if 'models' in args:
 print('gemini-test-high\tGemini Test (High)\ngemini-test-low\tGemini Test (Low)\nclaude-test-high\tClaude Test (High)',flush=True)
 sys.exit(0)
if '--settings' in args:
 settings=json.loads(option('--settings'))
 if settings.get('agentMode') not in ('accept-edits','auto','plan'):
  print('invalid agentMode',file=sys.stderr);sys.exit(1)
message=json.loads(sys.stdin.readline())['message']['content']
sid=option('--conversation','cli-session')
if message=='mismatch': sid='wrong-session'
emit({'event':'init','conversation_id':sid})
bridge=pathlib.Path(args[args.index('--add-dir')+1])
hooks=json.loads((bridge/'.agents/hooks.json').read_text())['quasar-interface']
def hook(event,extra=None):
 handlers=hooks[event]
 command=handlers[0]['command'] if event=='PreInvocation' else handlers[0]['hooks'][0]['command']
 payload={'hookEventName':event,'conversationId':sid}
 payload.update(extra or {})
 proc=subprocess.run(command,input=json.dumps(payload),text=True,capture_output=True,shell=True,timeout=10)
 if proc.returncode: raise RuntimeError(proc.stderr)
 return json.loads(proc.stdout)
if hook('PreInvocation').get('terminationBehavior')=='terminate':
 emit({'event':'result','result':{'conversation_id':sid,'status':'ERROR','error':'session not saved'}})
 sys.exit(1)
if message=='permission':
 decision=hook('PreToolUse',{'toolCall':{'id':'one','name':'run_command','args':{'CommandLine':'echo test'}}})
 answer=decision.get('decision','missing')
elif message=='cancel':
 print(json.dumps({'event':'step_update','step_update':{'conversation_id':sid,'step_type':'agent_response','text_delta':'partial'}}),flush=True)
 time.sleep(120)
 sys.exit(0)
elif message=='disconnect':
 print('broken cli',file=sys.stderr,flush=True)
 sys.exit(3)
else: answer='Привет '+option('--model','default')+' '+sid
emit({'event':'step_update','step_update':{'conversation_id':sid,'step_type':'agent_response','text_delta':answer}})
emit({'event':'result','result':{'conversation_id':sid,'status':'SUCCESS','response':answer}})

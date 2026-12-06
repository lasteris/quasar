import json,os,pathlib,queue,subprocess,sys,tempfile,threading,unittest
ROOT=pathlib.Path(__file__).resolve().parents[1]
class RelayTests(unittest.TestCase):
 def launch(self,folder,prompt):
  p=subprocess.Popen([sys.executable,'-u',str(ROOT/'src/cli/remote.py')],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True,encoding='utf-8')
  p.stdin.write(json.dumps({'action':'turn','cwd':folder,'folders':[folder],'session':'remote-resume','prompt':prompt,'mode':'review','executable':[sys.executable,str(ROOT/'tests/fake_cli.py')]})+'\n');p.stdin.flush()
  q=queue.Queue()
  def read():
   for line in p.stdout:
    if line.startswith('{'):q.put(json.loads(line))
  threading.Thread(target=read,daemon=True).start()
  return p,q
 def test_remote_permissions_roundtrip_and_eof(self):
  with tempfile.TemporaryDirectory() as folder:
   p,q=self.launch(folder,'permission')
   try:
    while True:
     v=q.get(timeout=8)
     if 'quasar_hook' in v:
      hook=v['quasar_hook'];payload=hook['payload']
      response={} if payload['hookEventName']=='PreInvocation' else {'decision':'deny'}
      p.stdin.write(json.dumps({'event':'hook_reply','id':hook['id'],'response':response})+'\n');p.stdin.flush()
     if v.get('event')=='result':
      self.assertEqual(v['result']['response'],'deny');break
    self.assertEqual(p.wait(timeout=5),0)
   finally:
    p.stdin.close()
    if p.poll() is None:p.kill();p.wait()
    p.stdout.close();p.stderr.close()
    if not p.stdin.closed:p.stdin.close()
 def test_eof_stops_a_running_remote_turn(self):
  with tempfile.TemporaryDirectory() as folder:
   p,q=self.launch(folder,'cancel')
   try:
    while True:
     v=q.get(timeout=8)
     if 'quasar_hook' in v:
      p.stdin.write(json.dumps({'event':'hook_reply','id':v['quasar_hook']['id'],'response':{}})+'\n');p.stdin.flush()
     if v.get('step_update',{}).get('text_delta')=='partial':break
    p.stdin.close();self.assertEqual(p.wait(timeout=5),0)
   finally:
    if p.poll() is None:p.kill();p.wait()
    p.stdout.close();p.stderr.close()
    if not p.stdin.closed:p.stdin.close()
 def test_open_pipe_without_client_heartbeat_expires(self):
  with tempfile.TemporaryDirectory() as folder:
   p,q=self.launch(folder,'cancel')
   try:
    while True:
     v=q.get(timeout=8)
     if 'quasar_hook' in v:
      p.stdin.write(json.dumps({'event':'hook_reply','id':v['quasar_hook']['id'],'response':{}})+'\n');p.stdin.flush()
     if v.get('step_update',{}).get('text_delta')=='partial':break
    self.assertEqual(p.wait(timeout=18),0)
   finally:
    if p.poll() is None:p.kill();p.wait()
    p.stdout.close();p.stderr.close();p.stdin.close()
 def test_remote_usage_action(self):
  with tempfile.TemporaryDirectory() as folder:
   p=subprocess.Popen([sys.executable,'-u',str(ROOT/'src/cli/remote.py')],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True,encoding='utf-8')
   try:
    p.stdin.write(json.dumps({'action':'usage','cwd':folder,'folders':[],'mode':'policy','executable':[sys.executable,str(ROOT/'tests/fake_cli.py')]})+'\n');p.stdin.flush()
    payload=None
    for line in p.stdout:
     if line.startswith('{'):
      payload=json.loads(line);break
    self.assertIsNotNone(payload)
    self.assertEqual(payload['status'],'SUCCESS')
    self.assertEqual(payload['command']['name'],'usage')
    self.assertEqual(len(payload['command']['data']['groups']),2)
    self.assertEqual(p.wait(timeout=5),0)
   finally:
    if p.poll() is None:p.kill();p.wait()
    p.stdout.close();p.stderr.close();p.stdin.close()
 def test_remote_session_reuses_single_subprocess(self):
  with tempfile.TemporaryDirectory() as folder:
   p=subprocess.Popen([sys.executable,'-u',str(ROOT/'src/cli/remote.py')],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True,encoding='utf-8')
   q=queue.Queue()
   def read():
    for line in p.stdout:
     if line.startswith('{'):q.put(json.loads(line))
   threading.Thread(target=read,daemon=True).start()
   try:
    p.stdin.write(json.dumps({'action':'session','cwd':folder,'folders':[folder],'session':'remote-resume','mode':'review','executable':[sys.executable,str(ROOT/'tests/fake_cli.py')]})+'\n');p.stdin.flush()
    responses=[]
    for _ in range(2):
     p.stdin.write(json.dumps({'event':'user','message':{'content':'pid-and-hook'}})+'\n');p.stdin.flush()
     while True:
      v=q.get(timeout=8)
      if 'quasar_hook' in v:
       hook=v['quasar_hook']
       p.stdin.write(json.dumps({'event':'hook_reply','id':hook['id'],'response':{}})+'\n');p.stdin.flush()
      if v.get('event')=='result':
       responses.append(v['result']['response']);break
    self.assertEqual(responses[0],responses[1])
    p.stdin.write(json.dumps({'event':'cancel'})+'\n');p.stdin.flush()
    self.assertEqual(p.wait(timeout=5),0)
   finally:
    if p.poll() is None:p.kill();p.wait()
    p.stdout.close();p.stderr.close()
    if not p.stdin.closed:p.stdin.close()
if __name__=='__main__':unittest.main()

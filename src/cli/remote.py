"""Private stdio relay used by Quasar over SSH. Requires only Python 3 and agy."""
import json
import os
import pathlib
import queue
import shlex
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
import uuid

HOOK = r'''
import json, os, pathlib, sys, time, uuid
def deny(payload):
    if payload.get('hookEventName') == 'PreInvocation':
        return {'terminationBehavior':'terminate','injectSteps':[{'errorMessage':{'userMessage':'Quasar: connection lost or approval timed out'}}]}
    return {'decision':'deny','reason':'Quasar: approval not received'}
payload={}
try:
    sys.stdin.reconfigure(encoding='utf-8')
    payload=json.load(sys.stdin)
    directory=pathlib.Path(sys.argv[1])
    request_id=str(uuid.uuid4())
    request=directory/(request_id+'.request')
    response=directory/(request_id+'.response')
    temp=directory/(request_id+'.tmp')
    temp.write_text(json.dumps(payload),encoding='utf-8')
    temp.replace(request)
    deadline=time.monotonic()+290
    result=deny(payload)
    while time.monotonic()<deadline:
        try:
            if time.time()-(directory/'alive').stat().st_mtime>5: break
        except OSError: break
        if response.is_file():
            result=json.loads(response.read_text(encoding='utf-8'));break
        time.sleep(.04)
    request.unlink(missing_ok=True)
    response.unlink(missing_ok=True)
except Exception:
    result=deny(payload)
print(json.dumps(result),flush=True)
'''


def terminate(process):
    if process.stdin and not process.stdin.closed:
        try:
            process.stdin.close()
        except OSError:
            pass
    if process.poll() is None:
        try:
            process.wait(timeout=0.2)
            return
        except subprocess.TimeoutExpired:
            pass
    # The POSIX process group belongs to this relay, including command descendants.
    if process.poll() is None:
        if os.name == 'posix':
            try:
                os.killpg(process.pid, signal.SIGTERM)
                time.sleep(.15)
                if process.poll() is None:
                    os.killpg(process.pid, signal.SIGKILL)
            except (ProcessLookupError, PermissionError):
                pass
        else:
            try:
                subprocess.run(['taskkill', '/PID', str(process.pid), '/T', '/F'],
                               stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                               creationflags=0x08000000, timeout=0.5)
            except (OSError, subprocess.TimeoutExpired):
                pass
    if process.poll() is None:
        process.kill()
    process.wait()


def main():
    sys.stdin.reconfigure(encoding='utf-8')
    sys.stdout.reconfigure(encoding='utf-8', line_buffering=True)
    config = json.loads(sys.stdin.readline())
    cwd = pathlib.Path(config['cwd'])
    if not cwd.is_dir():
        raise RuntimeError('Remote project folder does not exist: '+str(cwd))
    executable = config.get('executable') or [shutil.which('agy')]
    if not executable[0]:
        raise RuntimeError('agy was not found in the remote login PATH')
    print('QUASAR_AGY_EXECUTABLE='+executable[0], flush=True)
    incoming = queue.Queue()

    def control():
        try:
            for line in sys.stdin:
                if not line.strip():
                    continue
                incoming.put(('control', json.loads(line)))
        except Exception as error:
            incoming.put(('control_error', str(error)))
        finally:
            incoming.put(('eof', None))

    threading.Thread(target=control, daemon=True).start()
    hook_id = config.get('hook_id')
    if isinstance(hook_id, str) and hook_id and all(c.isalnum() or c in '-_' for c in hook_id):
        temp_ctx = None
        directory = pathlib.Path.home() / '.cache' / 'quasar' / 'hooks' / hook_id
        directory.mkdir(parents=True, exist_ok=True)
        for pattern in ('*.request', '*.response', '*.tmp', '*.reply-tmp'):
            for stale in directory.glob(pattern):
                stale.unlink(missing_ok=True)
    else:
        temp_ctx = tempfile.TemporaryDirectory(prefix='quasar-cli-')
        directory = pathlib.Path(temp_ctx.name)
    name = str(directory)
    try:
        (directory/'.agents').mkdir(exist_ok=True)
        hook = directory/'hook.py'
        hook.write_text(HOOK, encoding='utf-8')
        hook_args = [sys.executable, str(hook), name]
        hook_command = subprocess.list2cmdline(hook_args) if os.name == 'nt' else shlex.join(hook_args)
        handler = {'type':'command', 'command':hook_command, 'timeout':300}
        (directory/'.agents/hooks.json').write_text(json.dumps({'quasar-interface':{
            'PreInvocation':[handler],
            'PreToolUse':[{'matcher':'*','hooks':[handler]}]}}), encoding='utf-8')
        (directory/'alive').write_text('alive')
        action = config['action']
        one_shot = action in ('catalog', 'usage')
        persistent = action == 'session'
        if action == 'catalog':
            args = executable + ['models']
        elif action == 'usage':
            args = executable + ['usage', '--json']
        else:
            args = executable + [
                '--input-format','stream-json','--output-format','stream-json','--add-dir',str(cwd)]
            for folder in config['folders']:
                if folder != str(cwd): args.extend(['--add-dir',folder])
            args.extend(['--add-dir',name])
            if config.get('session'): args.extend(['--conversation',config['session']])
            if config.get('model'): args.extend(['--model',config['model']])
            if config.get('mode', 'review') == 'review':
                args.extend(['--settings',json.dumps({'agentMode':'accept-edits','toolPermission':'request-review'})])
        process = subprocess.Popen(args,cwd=str(cwd),stdin=subprocess.PIPE,stdout=subprocess.PIPE,
                                   stderr=subprocess.PIPE,text=True,encoding='utf-8',errors='replace',start_new_session=True)

        def lines(stream, kind):
            try:
                for line in stream: incoming.put((kind,line.rstrip('\r\n')))
            finally:
                incoming.put(('stream_end',None))

        readers = [threading.Thread(target=lines,args=(process.stdout,'out'),daemon=True),
                   threading.Thread(target=lines,args=(process.stderr,'err'),daemon=True)]
        for reader in readers: reader.start()
        if not one_shot and not persistent:
            process.stdin.write(json.dumps({'event':'user','message':{'content':config['prompt']}})+'\n')
            process.stdin.flush()
            process.stdin.close()
        elif one_shot:
            process.stdin.close()
        pending = set()
        seen = set()
        ended = 0
        cancelled = False
        last_client = time.monotonic()
        last_alive = 0.0
        last_scan = 0.0
        try:
            while True:
                now_mono = time.monotonic()
                if now_mono - last_client > 12:
                    cancelled = True
                    print('Quasar: client heartbeat expired',file=sys.stderr,flush=True)
                    break
                if now_mono - last_alive >= 0.5:
                    try:
                        os.utime(directory/'alive', None)
                    except OSError:
                        (directory/'alive').write_text('alive')
                    last_alive = now_mono
                if now_mono - last_scan >= 0.04:
                    last_scan = now_mono
                    if len(seen) > 2048:
                        seen = set(pending)
                    for path in directory.glob('*.request'):
                        request_id = path.stem
                        try:
                            uuid.UUID(request_id)
                        except ValueError:
                            continue
                        if request_id in seen: continue
                        try:
                            payload = json.loads(path.read_text(encoding='utf-8'))
                        except Exception:
                            continue
                        seen.add(request_id)
                        pending.add(request_id)
                        print(json.dumps({'quasar_hook':{'id':request_id,'payload':payload}}),flush=True)
                try:
                    kind, value = incoming.get(timeout=.025)
                except queue.Empty:
                    continue
                if kind == 'control': last_client = time.monotonic()
                if kind in ('eof','control_error') or (kind=='control' and value.get('event')=='cancel'):
                    cancelled = True
                    break
                if kind == 'out': print(value,flush=True)
                elif kind == 'err': print(value,file=sys.stderr,flush=True)
                elif kind == 'stream_end':
                    ended += 1
                    if ended == 2:
                        try:
                            process.wait(timeout=2)
                        except subprocess.TimeoutExpired:
                            pass
                        break
                elif kind == 'control' and value.get('event')=='user' and persistent:
                    if not process.stdin.closed:
                        try:
                            process.stdin.write(json.dumps(value)+'\n')
                            process.stdin.flush()
                        except (OSError, BrokenPipeError):
                            pass
                elif kind == 'control' and value.get('event')=='hook_reply':
                    request_id=value.get('id')
                    if request_id not in pending or 'response' not in value: continue
                    pending.remove(request_id)
                    if not (directory/(request_id+'.request')).is_file(): continue
                    temp=directory/(request_id+'.reply-tmp')
                    temp.write_text(json.dumps(value['response']),encoding='utf-8')
                    temp.replace(directory/(request_id+'.response'))
        finally:
            (directory/'alive').unlink(missing_ok=True)
            terminate(process)
            for reader in readers: reader.join(timeout=1)
            for stream in (process.stdout, process.stderr):
                if stream:
                    try:
                        stream.close()
                    except OSError:
                        pass
        return 0 if cancelled else process.returncode
    finally:
        if temp_ctx is not None:
            temp_ctx.cleanup()


if __name__ == '__main__':
    try:
        code = main()
        sys.stdout.flush()
        sys.stderr.flush()
        os._exit(code)
    except Exception as error:
        print('Quasar SSH: '+str(error), file=sys.stderr, flush=True)
        os._exit(1)

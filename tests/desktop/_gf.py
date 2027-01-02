import sys,time,subprocess
sys.path.insert(0,'tests/desktop')
from desktop import BIN, wait
from test_shell import Shell
with Shell() as d:
    d.open(str(BIN/"iterum-settings"),"look"); time.sleep(2)
    code='''
import gi
gi.require_version("Atspi","2.0")
from gi.repository import Atspi
def walk(o,d=0):
    for i in range(o.get_child_count()):
        c=o.get_child_at_index(i)
        if c is None: continue
        if c.get_role_name() in("text","entry","search box","editbar") or "setting" in (c.get_name() or "").lower():
            r=None
            try: r=c.get_component_iface() and c.get_component_iface().grab_focus()
            except Exception as e: r=repr(e)
            print(c.get_role(),int(c.get_role()),c.get_role_name(),repr(c.get_name()),"focus:",r,"ifaces",c.get_interfaces(),"parent",c.get_parent().get_role_name(),c.get_parent().get_name(), c.get_state_set().contains(Atspi.StateType.FOCUSABLE))
        walk(c,d+1)
walk(Atspi.get_desktop(0))
'''
    print(subprocess.run(["python3","-c",code],env=d.env,capture_output=True,text=True))

# The socket tracer (online_two_hosts.sh socket-trace, online_off.sh): gdb catchpoints on the socket and socketpair
# system calls, one SOCKETCALL line per call (on entry). Run: gdb -q -batch -x socktrace.gdb --args PROGRAM ARGS.
set pagination off
set confirm off
set debuginfod enabled off
python
import gdb
def on_stop(ev):
    if not isinstance(ev, gdb.BreakpointEvent):
        return
    rax = int(gdb.parse_and_eval("$rax")) & 0xFFFFFFFFFFFFFFFF
    if rax != 0xFFFFFFFFFFFFFFDA:   # -ENOSYS: the call's entry (the stop at its return has the result)
        return
    nr = int(gdb.parse_and_eval("$orig_rax"))
    print("SOCKETCALL %s domain=%d" % ("socket" if nr == 41 else "socketpair", int(gdb.parse_and_eval("$rdi")) & 0xFFFFFFFF))
gdb.events.stop.connect(on_stop)
end
catch syscall socket
catch syscall socketpair
run
# Keep going until the program is gone ("continue" then fails and ends the script); every stop runs the handler.
while 1
continue
end

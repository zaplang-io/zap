# Golden fixture: net.set_timeout bounds accept (epic #2000 PR B, #1984). A
# listener with a 50 ms timeout and no incoming connection makes net.accept raise
# a catchable TimeoutError instead of waiting forever (the pre-#1984 silent bug).
# Name carries "timeout" so the harness runs it in the conservative lane.

def main():
    with net.listen("127.0.0.1", 0) as l:
        net.set_timeout(l, 50)
        try:
            auto c = net.accept(l)
            print("no-timeout")
        except TimeoutError:
            print("accept timed out")

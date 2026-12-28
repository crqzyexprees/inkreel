import sys, subprocess, resource, time
t = time.time(); r = subprocess.call(sys.argv[1:]); u = resource.getrusage(resource.RUSAGE_CHILDREN)
print(f'TIMED exit {r} wall {time.time() - t:.0f} s  cpu {u.ru_utime + u.ru_stime:.0f} s  peak memory {u.ru_maxrss / 1024:.0f} MB', flush=True)

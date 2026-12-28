import sys,subprocess,resource,time
t=time.time(); r=subprocess.run(sys.argv[1:]); u=resource.getrusage(resource.RUSAGE_CHILDREN)
print(f"TIMED wall {time.time()-t:.1f}s cpu {u.ru_utime+u.ru_stime:.1f}s peak {u.ru_maxrss/1024:.0f} MB exit {r.returncode}",file=sys.stderr)

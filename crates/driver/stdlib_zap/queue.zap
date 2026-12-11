# Many producers and consumers share the condition lock. Every predicate is
# checked again after waking, using one deadline for the complete operation.
import math
import sync
import time
import threading

@exception
struct Empty:
    str message

@exception
struct Full:
    str message

@exception
struct ShutDown:
    str message

def _deadline(bool block, Optional[float64] timeout) -> Optional[float64]:
    if not block or timeout.is_none():
        return None
    float64 seconds = timeout.unwrap()
    if math.isnan(seconds) or seconds < 0.0:
        raise ValueError("queue timeout must be nonnegative")
    if seconds > threading.TIMEOUT_MAX:
        raise OverflowError("queue timeout exceeds threading.TIMEOUT_MAX")
    return time.monotonic() + seconds

@shareable
struct BlockingQueue[T]:
    deque[T] _items
    sync.Condition _condition
    int64 _limit
    bool _lifo
    Optional[fn(T, T) -> bool] _less
    int64 _unfinished = 0
    bool _closed = False

    def qsize(self) -> int64:
        with self._condition:
            return len(self._items)

    def empty(self) -> bool:
        return self.qsize() == 0

    def full(self) -> bool:
        with self._condition:
            return self._limit > 0 and len(self._items) >= self._limit

    def put(self, T item, bool block = True, Optional[float64] timeout = None):
        auto deadline = _deadline(block, timeout)
        with self._condition:
            while not self._closed and self._limit > 0 and len(self._items) >= self._limit:
                if not block:
                    raise Full("queue is full")
                if deadline.is_some():
                    float64 remaining = deadline.unwrap() - time.monotonic()
                    if remaining <= 0.0:
                        raise Full("queue put timed out")
                    self._condition.wait_timeout(remaining)
                else:
                    self._condition.wait()
            if self._closed:
                raise ShutDown("queue is shut down")
            if self._unfinished == 9223372036854775807:
                raise OverflowError("queue unfinished task count overflow")
            if self._less.is_some():
                fn(T, T) -> bool less = self._less.unwrap()
                int64 lo = 0
                int64 hi = len(self._items)
                while lo < hi:
                    int64 mid = lo + (hi - lo) // 2
                    if less(item, self._items.get(mid)):
                        hi = mid
                    else:
                        lo = mid + 1
                self._items.insert(lo, item)
            else:
                self._items.append(item)
            self._unfinished += 1
            self._condition.notify_all()

    def put_nowait(self, T item):
        self.put(item, block=False)

    def get(self, bool block = True, Optional[float64] timeout = None) -> T:
        auto deadline = _deadline(block, timeout)
        with self._condition:
            while len(self._items) == 0:
                if self._closed:
                    raise ShutDown("queue is shut down")
                if not block:
                    raise Empty("queue is empty")
                if deadline.is_some():
                    float64 remaining = deadline.unwrap() - time.monotonic()
                    if remaining <= 0.0:
                        raise Empty("queue get timed out")
                    self._condition.wait_timeout(remaining)
                else:
                    self._condition.wait()
            T item = self._items.pop() if self._lifo else self._items.popleft()
            self._condition.notify_all()
            return item

    def get_nowait(self) -> T:
        return self.get(block=False)

    def task_done(self):
        with self._condition:
            if self._unfinished == 0:
                raise ValueError("task_done called too many times")
            self._unfinished -= 1
            if self._unfinished == 0:
                self._condition.notify_all()

    def join(self):
        with self._condition:
            while self._unfinished > 0:
                self._condition.wait()

    def shutdown(self, bool immediate = False):
        with self._condition:
            self._closed = True
            if immediate:
                self._unfinished = max(0, self._unfinished - len(self._items))
                self._items.clear()
            self._condition.notify_all()

def Queue[T](int64 maxsize = 0) -> BlockingQueue[T]:
    return BlockingQueue[T](
        _items=deque[T](),
        _condition=sync.Condition(),
        _limit=maxsize,
        _lifo=False,
        _less=None,
    )

def LifoQueue[T](int64 maxsize = 0) -> BlockingQueue[T]:
    return BlockingQueue[T](
        _items=deque[T](),
        _condition=sync.Condition(),
        _limit=maxsize,
        _lifo=True,
        _less=None,
    )

def _priority_less[T](T left, T right) -> bool:
    return left < right

def PriorityQueue[T](int64 maxsize = 0) -> BlockingQueue[T]:
    fn(T, T) -> bool less = lambda left, right: _priority_less[T](left, right)
    return BlockingQueue[T](
        _items=deque[T](),
        _condition=sync.Condition(),
        _limit=maxsize,
        _lifo=False,
        _less=less,
    )

def SimpleQueue[T]() -> BlockingQueue[T]:
    return Queue[T]()

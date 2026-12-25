// Pool infrastructure: PooledBuffer methods/Drop, StringInterner methods, MemoryPool methods
//
// This file is included by memory_manager.rs and shares its module scope.
// Do NOT add `use` imports or `#!` inner attributes here.

impl StringInterner {
    fn new(max_size: usize) -> Self {
        Self {
            strings: RwLock::new(FxHashSet::default()),
            total_size: Mutex::new(0),
            max_size,
        }
    }

    /// Get current memory usage
    fn memory_usage(&self) -> usize {
        *self.total_size.lock()
    }

    /// Clear all interned strings
    fn clear(&self) {
        self.strings.write().clear();
        *self.total_size.lock() = 0;
    }
}

impl MemoryPool {
    fn new(max_size: usize) -> Self {
        Self {
            buffers: Mutex::new(VecDeque::new()),
            total_size: Mutex::new(0),
            max_size,
            allocation_count: Mutex::new(0),
            reuse_count: Mutex::new(0),
        }
    }

    /// Get pool statistics
    fn stats(&self) -> PoolStats {
        let buffers = self.buffers.lock();
        let total_size = *self.total_size.lock();
        let allocation_count = *self.allocation_count.lock();
        let reuse_count = *self.reuse_count.lock();

        PoolStats {
            buffer_count: buffers.len(),
            total_size,
            allocation_count,
            reuse_count,
            reuse_ratio: if allocation_count > 0 {
                reuse_count as f64 / allocation_count as f64
            } else {
                0.0
            },
        }
    }

    /// Clear all buffers
    fn clear(&self) {
        self.buffers.lock().clear();
        *self.total_size.lock() = 0;
    }
}

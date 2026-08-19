import assert from 'node:assert/strict'
import test from 'node:test'

import {
  appendBoundedLog,
  matchesLogFilter,
  normalizeLogRecord
} from '../src/lib/log-record.mjs'

test('normalizes a valid log record into display-safe strings', () => {
  assert.deepEqual(
    normalizeLogRecord({
      timestamp: '2026-08-19 10:00:00.000',
      level: 'info',
      tid: 7,
      file_name: 'worker.cpp',
      function_name: 'run',
      line: 42,
      msg: 'ready'
    }),
    {
      type: 'log',
      timestamp: '2026-08-19 10:00:00.000',
      level: 'INFO',
      tid: '7',
      file_name: 'worker.cpp',
      function_name: 'run',
      line: '42',
      msg: 'ready'
    }
  )
})

test('rejects malformed records before the template can render them', () => {
  const malformed = [
    null,
    [],
    {},
    { msg: {} },
    { msg: 'bad level', level: 1 },
    { msg: 'bad location', file_name: {} }
  ]

  for (const record of malformed) {
    assert.equal(normalizeLogRecord(record), null)
  }
})

test('keeps only the newest records when the log limit is reached', () => {
  const logs = [{ msg: 'one' }, { msg: 'two' }]

  appendBoundedLog(logs, { msg: 'three' }, 2)

  assert.deepEqual(logs, [{ msg: 'two' }, { msg: 'three' }])
})

test('filters normalized fields without assuming optional fields exist', () => {
  const record = normalizeLogRecord({ msg: 'Motor ready', level: 'info' })

  assert.equal(matchesLogFilter(record, 'motor'), true)
  assert.equal(matchesLogFilter(record, 'warn'), false)
})

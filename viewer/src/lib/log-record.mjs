const LEVEL_PATTERN = /^[A-Z][A-Z0-9_-]{0,15}$/

function optionalString(value, allowNumber = false) {
  if (value === undefined || value === null || value === '') return undefined
  if (typeof value === 'string') return value
  if (allowNumber && (typeof value === 'number' || typeof value === 'bigint')) {
    return String(value)
  }
  return null
}

export function normalizeLogRecord(value) {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return null
  if (typeof value.msg !== 'string') return null

  const level = optionalString(value.level)
  const tid = optionalString(value.tid, true)
  const fileName = optionalString(value.file_name)
  const functionName = optionalString(value.function_name)
  const line = optionalString(value.line, true)
  const timestamp = value.timestamp

  if ([level, tid, fileName, functionName, line].includes(null)) return null
  if (
    timestamp !== undefined &&
    typeof timestamp !== 'string' &&
    typeof timestamp !== 'number' &&
    typeof timestamp !== 'bigint'
  ) {
    return null
  }

  const normalizedLevel = level?.trim().toUpperCase()
  if (normalizedLevel && !LEVEL_PATTERN.test(normalizedLevel)) return null

  return {
    type: 'log',
    ...(timestamp !== undefined && { timestamp }),
    ...(normalizedLevel && { level: normalizedLevel }),
    ...(tid !== undefined && { tid }),
    ...(fileName !== undefined && { file_name: fileName }),
    ...(functionName !== undefined && { function_name: functionName }),
    ...(line !== undefined && { line }),
    msg: value.msg
  }
}

export function appendBoundedLog(logs, log, limit) {
  logs.push(log)
  if (logs.length > limit) logs.splice(0, logs.length - limit)
}

export function matchesLogFilter(log, filter) {
  const query = filter.trim().toLowerCase()
  if (!query) return true

  return [log.msg, log.level, log.tid, log.file_name, log.function_name].some(value =>
    value?.toLowerCase().includes(query)
  )
}

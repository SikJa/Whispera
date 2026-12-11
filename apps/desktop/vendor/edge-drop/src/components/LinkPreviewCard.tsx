import React, { useMemo } from 'react'
import { parseUrlPreview, type UrlPreviewInfo } from '../lib/urlPreview'
import { LinkIcon } from './icons'

// Cards remount on every tab switch; parse each URL once per session (bounded).
const parsed = new Map<string, UrlPreviewInfo>()
function cachedPreview(url: string): UrlPreviewInfo {
  let info = parsed.get(url)
  if (!info) {
    info = parseUrlPreview(url)
    if (parsed.size >= 500) parsed.delete(parsed.keys().next().value!)
    parsed.set(url, info)
  }
  return info
}

interface LinkPreviewCardProps {
  url: string
  compact?: boolean
  onClick?: (e: React.MouseEvent) => void
}

export const LinkPreviewCard: React.FC<LinkPreviewCardProps> = ({
  url,
  compact = false,
  onClick
}) => {
  const info: UrlPreviewInfo = useMemo(() => cachedPreview(url), [url])

  // Clean, professional display:
  // Top: Link SVG + Domain (e.g. 🔗 github.com)
  const domain = info.domain || 'link'

  // Clean URL without protocol (e.g. linkedin.com/in/gaurav-jha-hr)
  const displayUrl = info.cleanUrl.replace(/^https?:\/\//, '')

  // Main: Clean, human-readable title if distinct from domain and URL
  const rawTitle = info.title?.trim()
  const hasDistinctTitle = Boolean(
    rawTitle &&
    rawTitle.toLowerCase() !== displayUrl.toLowerCase() &&
    rawTitle.toLowerCase() !== domain.toLowerCase()
  )
  const displayTitle = hasDistinctTitle ? rawTitle : displayUrl

  return (
    <div
      className={`link-card${compact ? ' compact' : ''}`}
      onClick={onClick}
    >
      <div className="link-card-top">
        <LinkIcon width={12} height={12} className="link-card-icon" />
        <span className="link-card-domain">{domain}</span>
      </div>

      <div className="link-card-body" title={info.cleanUrl}>
        {displayTitle}
      </div>

      {hasDistinctTitle && (
        <div className="link-card-url" title={info.cleanUrl}>
          {displayUrl}
        </div>
      )}
    </div>
  )
}

export default LinkPreviewCard

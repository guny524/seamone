---
name: "Seamone"
description: "차분하고 정돈된 macOS 로컬 받아쓰기 키보드 Seamone을 위한 디자인 시스템"
---

## Overview

Seamone은 macOS에서 로컬로 동작하는 차분하고 깔끔한 한국어 받아쓰기 키보드 도구입니다. 불필요한 장식이나 AI 부가 기능 없이, 사용자가 글을 쓰는 창(예: 메일, 문서)의 흐름을 방해하지 않으면서 현재 상태와 음성 입력 시간만 명확히 전달하는 **Minimalism** 및 **macOS 네이티브 유틸리티** 스타일을 따릅니다.

## Colors

전체 화면은 눈이 편안한 미색 배경(`#f8f9f7`) 위에 순백색 카드(`#ffffff`)와 얇은 테두리(`#d5dfdc`)로 층위를 구분합니다. 청록색(`#006a60`)을 유일한 기능적 강조색으로 사용하여 마이크 활성 상태와 입력 커서를 표시합니다.

- **Primary (`#006a60`):** 활성 받아쓰기 상태, 마이크 아이콘, 음량 파형 및 삽입 커서.
- **Primary Dark (`#00524a`):** 호버 및 눌림 상태의 강조색.
- **Primary Light (`#e8f3f0`):** 활성 상태 배지 또는 옅은 강조 배경.
- **Surface (`#f8f9f7`) & Card (`#ffffff`):** 차분한 작업 공간 배경과 떠 있는 상태 막대 카드.
- **Text (`#192c2b`) & Secondary (`#4f5e5c`):** 높은 가독성의 본문 텍스트와 보조 안내 문구.
- **Outline (`#d5dfdc`):** 카드와 입력 영역을 구분하는 1px 얇은 선.
- **Error (`#ba1a1a`):** 취소 또는 오류 상태 표시.

```yaml
colors:
  light:
    primary: "#006a60"
    on-primary: "#ffffff"
    primary-dark: "#00524a"
    on-primary-dark: "#ffffff"
    primary-light: "#e8f3f0"
    on-primary-light: "#192c2b"
    surface: "#f8f9f7"
    on-surface: "#192c2b"
    surface-card: "#ffffff"
    on-surface-card: "#192c2b"
    on-surface-muted: "#4f5e5c"
    outline: "#d5dfdc"
    error: "#ba1a1a"
    on-error: "#ffffff"
```

## Typography

한국어 UI 가독성을 위해 **Noto Sans KR**(macOS 네이티브 환경에서는 Apple SD Gothic Neo 우선)을 기본 서체로 사용하며, 녹음 시간(`m:ss.s`)과 수치에는 **Spline Sans Mono** 고정폭 서체와 `tabular-nums`를 적용해 숫자가 흔들리지 않도록 합니다.

```yaml
typography:
  headline-md:
    fontFamily: "Noto Sans KR"
    fontSize: 20px
    fontWeight: 600
    lineHeight: 28px
    letterSpacing: -0.2px
  title-md:
    fontFamily: "Noto Sans KR"
    fontSize: 15px
    fontWeight: 600
    lineHeight: 22px
    letterSpacing: -0.1px
  body-md:
    fontFamily: "Noto Sans KR"
    fontSize: 14px
    fontWeight: 400
    lineHeight: 22px
    letterSpacing: 0px
  body-sm:
    fontFamily: "Noto Sans KR"
    fontSize: 13px
    fontWeight: 400
    lineHeight: 18px
    letterSpacing: 0px
  label-md:
    fontFamily: "Noto Sans KR"
    fontSize: 13px
    fontWeight: 500
    lineHeight: 18px
    letterSpacing: 0px
  label-sm:
    fontFamily: "Noto Sans KR"
    fontSize: 11px
    fontWeight: 400
    lineHeight: 16px
    letterSpacing: 0px
  mono-timer:
    fontFamily: "Spline Sans Mono"
    fontSize: 14px
    fontWeight: 500
    lineHeight: 20px
    letterSpacing: 0px
```

## Layout & Spacing

4px 기반의 정교한 간격 체계를 따릅니다. 플로팅 상태 막대는 화면 하단 중앙에 충분한 여백을 두고 배치하여 작업 중인 메일 본문을 가리지 않습니다.

```yaml
spacing:
  xs: 4px
  sm: 8px
  md: 12px
  lg: 16px
  xl: 24px
  2xl: 32px
```

## Elevation & Depth

macOS 네이티브 윈도우와 플로팅 HUD의 느낌을 살리기 위해 과한 그림자를 피하고, `1px`의 얇은 테두리(`#d5dfdc`)와 부드럽고 확산된 저대비 그림자(`0 12px 32px -8px rgba(25, 44, 43, 0.12)`)를 조합합니다.

## Shapes

모든 카드, 버튼, 상태 막대는 `10px`의 일관된 모서리 반경을 사용하여 단정하고 통일된 인상을 줍니다. 내부 작은 배지나 키캡은 `6px`로 한 단계 낮춰 중첩 조화를 유지합니다.

```yaml
rounded:
  sm: 6px
  DEFAULT: 10px
  md: 10px
  lg: 12px
  full: 9999px
```

## Motion & Micro-interaction

상태 전환은 120ms 이내로 즉각 반응하며, 음량 파형은 입력 음성에 맞춰 부드럽게 움직입니다.

```yaml
motion:
  state-change:
    duration: 120ms
    delay: 0ms
    timingFunction: ease-out
```

## Voice & Content Strategy

- 모든 UI 텍스트는 간결하고 자연스러운 한국어로 작성합니다.
- 시간 표기는 항상 `m:ss.s` 형식(예: `0:12.4`)을 유지합니다.
- 번역, 요약, AI 질문, 로그인, 클라우드 동기화 등 받아쓰기 본질과 무관한 문구나 기능은 절대 포함하지 않습니다.
- UI 내부에 화면 번호나 설계 설명을 노출하지 않습니다.

## Components

Component implementations live as individual HTML sticker sheet files in
`components/`. Each file contains the canonical, styled HTML components with
`<!-- COMPONENT: name -->` comment markers. Read each file before use.

- **Badge** → `@components/badge.html` — `badge-numeric`, `badge-dot`
- **Button** → `@components/button.html` — `button-primary`, `button-icon`, `button-with-icon`
- **Card** → `@components/card.html` — `card-elevated`, `card-action`, `card-interactive`, `card-interactive-2`
- **Typography** → `@components/typography.html` — `typography-display`, `typography-body`, `typography-label`

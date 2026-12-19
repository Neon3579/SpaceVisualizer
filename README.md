# SpaceVisualizer

**SpaceSniffer** 스타일의 중첩 Squarified 트리맵과 **TreeSize Free** 스타일의 계층형 폴더 트리를 결합하고, **Obsidian + Aurora Glass** 모던 UI로 설계한 **Rust 네이티브 고속 Windows 디스크 용량 분석기**입니다.

## 주요 기능

- **고속 병렬 스캔 엔진 (`rayon` + `crossbeam-channel`)**
  - 멀티코어 병렬 디렉토리 탐색 및 스캔 중 실시간 트리맵 프리뷰 갱신
  - Windows NTFS 심볼릭 링크·정션(Reparse Point) 무한 루프 및 중복 계산 방지
  - 권한 제한 시스템 폴더 안전 건너뛰기 및 스캔 제외 패턴(`node_modules`, `.git`, `target` 등) 설정 지원
- **모던 드라이브 대시보드 & 드래그 앤 드롭**
  - Win32 API(`GetDiskFreeSpaceExW`, `GetVolumeInformationW`) 기반 원형 도넛 게이지 드라이브 카드
  - 탐색기에서 폴더를 앱 창에 **드래그 앤 드롭**하면 즉시 스캔 시작
  - OneDrive Known Folder Move 환경까지 자동 대응하는 빠른 스캔(다운로드/문서/바탕화면/AppData 등)
- **SpaceSniffer 스타일 인터랙티브 중첩 트리맵 & 모션**
  - Bruls–Huizing–van Wijk Squarified Treemap + GPU 메쉬 쿠션 쉐이딩
  - 트리맵 줌 모핑, 글라이딩 호버/선택 링, 회전 쉐브론, 도넛 스위프 등 부드러운 60fps+ 모션 (설정에서 ON/OFF 가능)
  - **다중 선택(Multi-Selection)**: 트리맵 위 **드래그 영역 선택(Marquee)**, **`Ctrl + 클릭`** 개별 토글, **`Shift + 클릭`** 범위 선택, **`Ctrl + A`** 전체 선택
- **통합 좌측 레일 (폴더 트리 · 파일 유형 도넛 · 큰 파일 Top 50)**
  - 폴더 트리·큰 파일 목록에서도 `Ctrl`/`Shift` 클릭 및 `↑/↓`(+ `Shift`) 키보드 다중 선택 지원
  - 우클릭 배치 컨텍스트 메뉴, 플로팅 다중 선택 독, 일괄 경로 복사(`Ctrl+C`) 및 **일괄 휴지통 이동(`Delete`)**
- **환경 설정 & 다국어 (한국어 / English / 日本語)**
  - 첫 실행 시 Windows 시스템 표시 언어 자동 감지 (`GetUserDefaultUILanguage`), 설정은 `%APPDATA%\SpaceVisualizer\settings.json`에 자동 저장
  - 용량 단위(Windows / IEC / SI), 테마(다크/라이트), 색상 팔레트, 타일 밀도, 모서리 스타일, 스레드 수, 터미널 종류 등 세부 커스터마이징 지원

## 배포 및 요구사항

- **단일 실행 파일(`.exe`) 무설치 배포**: `x86_64-pc-windows-gnullvm` + `link-self-contained=yes` 빌드로 `libgcc`, `libwinpthread`, Visual C++ 재배포 패키지 등 외부 DLL 의존성이 전혀 없으며 Windows 10/11 기본 시스템 DLL 및 UCRT만 사용합니다.
- **시스템 요구사항**: Windows 10 / 11 (64-bit), OpenGL 지원 그래픽 드라이버

## 빌드 및 실행

```powershell
# 릴리즈 빌드
cargo build --release

# 실행 (홈 대시보드로 시작)
.\target\x86_64-pc-windows-gnullvm\release\space_visualizer.exe

# 특정 폴더를 지정하여 바로 스캔하며 시작
.\target\x86_64-pc-windows-gnullvm\release\space_visualizer.exe "C:\Users"
```

## 단축키

| 단축키 | 동작 |
| --- | --- |
| `드래그` / `Ctrl + 클릭` / `Shift + 클릭` | 트리맵 및 목록 다중 선택 / 범위 선택 |
| `Ctrl + A` / `Ctrl + C` / `Delete` | 전체 선택 / 선택 경로(들) 복사 / 선택 항목 휴지통 이동 |
| `Ctrl + F` / 폴더 드래그 앤 드롭 | 검색창 즉시 포커스 / 창에 폴더를 놓아 바로 스캔 |
| `더블클릭` / `Enter` | 폴더 내부로 확대(드릴다운) 또는 파일 탐색기에서 열기 |
| `↑` `↓` `←` `→` (`Shift` 조합) | 목록 키보드 탐색 · 폴더 펼침/접기 · 범위 확장 |
| `Backspace` / `Alt + ↑` | 상위 폴더로 이동 |
| `Alt + ←` / `Alt + →` (또는 마우스 측면 버튼) | 탐색 기록 뒤로 / 앞으로 |
| `F5` | 현재 루트 다시 스캔 |
| `Ctrl + ,` | 환경 설정 열기 / 닫기 |
| `Esc` | 팝오버 닫기 / 활성 필터 초기화 / 선택 해제 |

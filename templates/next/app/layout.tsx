import type { Metadata } from "next";
import "./globals.css";

export const metadata: Metadata = {
  title: "smtc2web 主题",
  description: "由 smtc2web-dev init 生成的主题",
};

export default function RootLayout({
  children,
}: Readonly<{ children: React.ReactNode }>) {
  return (
    <html lang="zh-CN">
      <body>{children}</body>
    </html>
  );
}
